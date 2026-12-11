//! 音效：全部在執行時合成，不放音檔（自製，不需授權）。
//!
//! 合成出來的單聲道 PCM 包成自訂的 Bevy 音源 [`Synth`]（實作 `Decodable`），不需要 Bevy 的 wav 等解碼 feature。
//! 引擎聲只給離聽者最近的 [`ENGINE_VOICES`] 台車：固定數量的音源輪流分配，網頁版的混音負擔有上限。
//! 所有音量乘上設定的音量；音量 0 時不產生任何音效實體，正在播的也全部移除。
//!
//! 沒有 Bevy 的 AudioPlugin（無頭測試）時照樣產生音效實體、到時移除，只是不出聲。
//! 網頁版在使用者互動前瀏覽器不讓出聲：音源照常排隊、不會 panic，`web/index.html` 在第一次按鍵或點擊時恢復播放。

use crate::camera::{PlayerCamera, ground_to_world};
use crate::save::SettingsRes;
use crate::sim_plugin::{PARKED, Round, SimStep, SimWorld};
use crate::state::AppState;
use bevy::audio::{
    AddAudioSource, AudioPlayer, AudioPlugin, AudioSink, AudioSinkPlayback, ChannelCount,
    Decodable, PlaybackSettings, SampleRate, Source, SpatialAudioSink, SpatialListener,
    SpatialScale, Volume,
};
use bevy::prelude::*;
use stay_alive_core::level::VehicleKind;
use stay_alive_core::rng::Rng;
use stay_alive_core::signal::PedLight;
use stay_alive_core::vehicle::{Phase, Vehicle};
use std::f32::consts::TAU;
use std::sync::Arc;
use std::time::Duration;

/// 合成的取樣率；音效頻寬不高，用低一點的取樣率省記憶體。
pub const RATE: u32 = 22_050;
/// 同時發出引擎聲的車輛數上限。
pub const ENGINE_VOICES: usize = 4;
/// 喇叭的兩個音（赫茲）。
const HORN_LOW: f32 = 400.0;
const HORN_HIGH: f32 = 500.0;
/// 引擎循環音的基頻（赫茲）；一秒的循環剛好整數個週期，接回開頭不會喀一聲。
const ENGINE_BASE: f32 = 45.0;
/// 空間音效的距離縮放：rodio 依（距離×縮放）的平方反比衰減，0.2 讓 5 公尺內全音量、10 公尺 25%、20 公尺約 6%。
const SPATIAL_SCALE: f32 = 0.2;
/// 聽者兩耳的間距（公尺）。
const EAR_GAP: f32 = 0.2;
/// 引擎音源的高度（公尺）。
const ENGINE_HEIGHT: f32 = 0.6;

/// 音效的種類。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SoundKind {
    /// 城市底噪（循環）。
    Ambience,
    /// 引擎聲（循環，掛在最近的幾台車上）。
    Engine,
    /// 行人號誌的嗶聲。
    Beep,
    /// 駕駛罵人時的喇叭。
    Horn,
    /// 被撞：煞車聲加悶悶的一聲「咚」。
    Crash,
    /// 選單移動。
    UiMove,
    /// 選單確認。
    UiConfirm,
}

impl SoundKind {
    /// 音量設定 100% 時的音量。
    fn gain(self) -> f32 {
        match self {
            SoundKind::Ambience => 0.18,
            SoundKind::Engine => 0.6,
            SoundKind::Beep => 0.35,
            SoundKind::Horn => 0.55,
            SoundKind::Crash => 0.8,
            SoundKind::UiMove => 0.4,
            SoundKind::UiConfirm => 0.45,
        }
    }
}

/// 每個音效實體都帶著它的種類。
#[derive(Component)]
pub struct Sfx(pub SoundKind);

/// 單次音效還剩幾秒；到 0 就移除實體（播放時間加一點餘裕）。
#[derive(Component)]
struct Lifetime(f32);

/// 引擎音源目前分給哪台車（core 的車輛編號）。
#[derive(Component)]
pub struct EngineSlot(pub Option<u64>);

/// 不禮讓的車擦身而過、駕駛罵人的那一刻；HUD 寫入，音效按喇叭。
#[derive(Message, Clone, Copy, Debug)]
pub struct DriverShout {
    /// 罵人的車（core 的車輛編號）。
    pub vehicle: u64,
}

/// 選單真的處理了一個按鍵：各畫面處理按鍵時寫入，音效播對應的介面音。
/// Esc（暫停、回上一個畫面）一律是 Move，確認與開始是 Confirm。
#[derive(Message, Clone, Copy, Debug, PartialEq, Eq)]
pub enum UiSound {
    /// 移動游標、翻頁、調整數值、Esc 暫停或回上一個畫面。
    Move,
    /// 確認、開始、繼續、重來。
    Confirm,
}

/// 合成好的一段單聲道聲音。
#[derive(Asset, TypePath, Clone, Debug)]
pub struct Synth {
    samples: Arc<[f32]>,
}

impl Synth {
    pub fn new(samples: Vec<f32>) -> Self {
        Synth {
            samples: samples.into(),
        }
    }

    /// 長度（秒）。
    pub fn secs(&self) -> f32 {
        self.samples.len() as f32 / RATE as f32
    }
}

/// 依序吐出 Synth 的樣本。
pub struct SynthDecoder {
    samples: Arc<[f32]>,
    pos: usize,
}

impl Iterator for SynthDecoder {
    type Item = bevy::audio::Sample;

    fn next(&mut self) -> Option<Self::Item> {
        let s = self.samples.get(self.pos).copied();
        self.pos += 1;
        s
    }
}

impl Source for SynthDecoder {
    fn current_span_len(&self) -> Option<usize> {
        // 聲道數與取樣率從頭到尾不變。
        None
    }

    fn channels(&self) -> ChannelCount {
        ChannelCount::MIN
    }

    fn sample_rate(&self) -> SampleRate {
        SampleRate::new(RATE).expect("取樣率不是 0")
    }

    fn total_duration(&self) -> Option<Duration> {
        Some(Duration::from_secs_f64(
            self.samples.len() as f64 / f64::from(RATE),
        ))
    }
}

impl Decodable for Synth {
    type Decoder = SynthDecoder;

    fn decoder(&self) -> SynthDecoder {
        SynthDecoder {
            samples: self.samples.clone(),
            pos: 0,
        }
    }
}

// ---- 合成（純函式） ----

fn len_of(secs: f32) -> usize {
    (secs * RATE as f32).round() as usize
}

/// 線性淡入 attack 個樣本、淡出 release 個樣本的包絡（0–1）。
fn envelope(i: usize, len: usize, attack: usize, release: usize) -> f32 {
    let a = if attack > 0 {
        (i as f32 / attack as f32).min(1.0)
    } else {
        1.0
    };
    let r = if release > 0 {
        ((len - i) as f32 / release as f32).min(1.0)
    } else {
        1.0
    };
    a.min(r)
}

/// 正弦波：頻率 freq、長 secs 秒、振幅 amp，頭尾各淡入淡出 5 毫秒（不會喀一聲）。
pub(crate) fn tone(freq: f32, secs: f32, amp: f32) -> Vec<f32> {
    let len = len_of(secs);
    let edge = len_of(0.005).min(len / 2);
    (0..len)
        .map(|i| {
            let t = i as f32 / RATE as f32;
            amp * envelope(i, len, edge, edge) * (TAU * freq * t).sin()
        })
        .collect()
}

/// 行人號誌的「嗶」。
pub(crate) fn beep() -> Vec<f32> {
    tone(1_000.0, 0.07, 0.6)
}

/// 喇叭：兩個音同時響 0.6 秒，略帶方波的粗糙感。
pub(crate) fn horn() -> Vec<f32> {
    let len = len_of(0.6);
    let (attack, release) = (len_of(0.01), len_of(0.04));
    (0..len)
        .map(|i| {
            let t = i as f32 / RATE as f32;
            let voice = |f: f32| (TAU * f * t).sin() + 0.25 * (TAU * 3.0 * f * t).sin();
            0.32 * envelope(i, len, attack, release) * (voice(HORN_LOW) + voice(HORN_HIGH))
        })
        .collect()
}

/// 被撞：短促的煞車聲，接著悶悶的一聲「咚」。不做尖叫或血腥效果。
pub(crate) fn crash() -> Vec<f32> {
    let len = len_of(1.0);
    let brake_len = len_of(0.42);
    let thud_at = len_of(0.36);
    let mut rng = Rng::new(0x5EED_C4A5);
    let mut out = vec![0.0f32; len];
    // 煞車：高頻帶一點顫動的摩擦音與高通的雜訊，淡入淡出。
    let mut phase = 0.0f32;
    let mut prev_noise = 0.0f32;
    for (i, o) in out.iter_mut().enumerate().take(brake_len) {
        let t = i as f32 / RATE as f32;
        let f = 2_300.0 - 500.0 * t / 0.42 + 40.0 * (TAU * 28.0 * t).sin();
        phase += TAU * f / RATE as f32;
        let white = rng.range(-1.0, 1.0);
        let hiss = white - prev_noise;
        prev_noise = white;
        let env = envelope(i, brake_len, len_of(0.02), len_of(0.08));
        *o += env * (0.16 * phase.sin() + 0.06 * hiss);
    }
    // 咚：音高快速下滑的低頻正弦，加上一小段低通雜訊，指數衰減。
    let mut phase = 0.0f32;
    let mut low = 0.0f32;
    for (k, o) in out.iter_mut().enumerate().skip(thud_at) {
        let t = (k - thud_at) as f32 / RATE as f32;
        let f = 42.0 + 70.0 * (-t / 0.05).exp();
        phase += TAU * f / RATE as f32;
        low += 0.08 * (rng.range(-1.0, 1.0) - low);
        let fade = envelope(k, len, len_of(0.0), len_of(0.03));
        let attack = (t / 0.004).min(1.0);
        *o += fade
            * attack
            * (0.85 * (-t / 0.18).exp() * phase.sin() + 0.9 * (-t / 0.05).exp() * low);
    }
    normalize(&mut out, 0.9);
    out
}

/// 選單移動的短音。
pub(crate) fn ui_move() -> Vec<f32> {
    tone(660.0, 0.045, 0.35)
}

/// 選單確認：兩個往上的短音。
pub(crate) fn ui_confirm() -> Vec<f32> {
    let mut s = tone(660.0, 0.06, 0.35);
    s.extend(tone(990.0, 0.08, 0.35));
    s
}

/// 引擎循環音：一秒、基頻 ENGINE_BASE 的諧波疊加，加上每秒 15 次的起伏（活塞的節奏）。
/// 所有成分在一秒內都是整數個週期，循環接縫連續。播放時依車速調整播放速度（音高）。
pub(crate) fn engine() -> Vec<f32> {
    let len = RATE as usize;
    let mut out: Vec<f32> = (0..len)
        .map(|i| {
            let t = i as f32 / RATE as f32;
            let tone: f32 = (1..=8)
                .map(|h| {
                    let h = h as f32;
                    (TAU * ENGINE_BASE * h * t + 0.7 * h).sin() / h
                })
                .sum();
            tone * (1.0 + 0.35 * (TAU * 15.0 * t).sin())
        })
        .collect();
    normalize(&mut out, 0.6);
    out
}

/// 城市底噪：四秒的低通棕色雜訊，結尾與開頭交叉淡化，循環接縫連續。
pub(crate) fn ambience() -> Vec<f32> {
    let len = len_of(4.0);
    let fade = len_of(0.5);
    let mut rng = Rng::new(0xC17F_A0B1);
    let mut brown = 0.0f32;
    let mut low = 0.0f32;
    let raw: Vec<f32> = (0..len + fade)
        .map(|_| {
            brown = (brown + 0.02 * rng.range(-1.0, 1.0)) * 0.998;
            low += 0.05 * (brown - low);
            low
        })
        .collect();
    // 開頭 fade 個樣本由「接在結尾後面的那段」淡入原本的開頭：結尾接回開頭時，樣本是連續的。
    let mut out: Vec<f32> = (0..len)
        .map(|i| {
            if i < fade {
                let w = i as f32 / fade as f32;
                raw[i] * w + raw[len + i] * (1.0 - w)
            } else {
                raw[i]
            }
        })
        .collect();
    let mean = out.iter().sum::<f32>() / len as f32;
    for s in &mut out {
        *s -= mean;
    }
    normalize(&mut out, 0.5);
    out
}

/// 把最大振幅調成 peak。
fn normalize(samples: &mut [f32], peak: f32) {
    let max = samples.iter().fold(0.0f32, |m, x| m.max(x.abs()));
    if max > 0.0 {
        for s in samples {
            *s *= peak / max;
        }
    }
}

/// 引擎聲的播放速度（1 是原音高）：隨車速升高；機車比汽車高頻，公車最低。
pub(crate) fn engine_rate(kind: VehicleKind, speed: f32) -> f32 {
    let base = match kind {
        VehicleKind::Car => 1.0,
        VehicleKind::Scooter => 1.9,
        VehicleKind::Bus => 0.7,
    };
    base * (0.75 + 0.07 * speed.clamp(0.0, 15.0))
}

/// 引擎聲的音量比例：怠速較小聲，12 公尺/秒以上全音量。
pub(crate) fn engine_gain(speed: f32) -> f32 {
    0.4 + 0.6 * (speed / 12.0).clamp(0.0, 1.0)
}

/// 行人號誌嗶聲的間隔（秒）：綠燈每秒一下，閃綠每秒四下；紅燈與沒有號誌不響。
pub(crate) fn beep_interval(light: PedLight) -> Option<f32> {
    match light {
        PedLight::Green => Some(1.0),
        PedLight::Flashing => Some(0.25),
        PedLight::Red | PedLight::Off => None,
    }
}

/// 模擬時間從 prev 走到 now 之間，有沒有跨過一次嗶聲的時間點。
pub(crate) fn beep_due(light: PedLight, prev: f32, now: f32) -> bool {
    beep_interval(light).is_some_and(|i| now > prev && (now / i).floor() > (prev / i).floor())
}

/// 引擎音源的分配：原本分到的車還在 wanted 裡就繼續跟著它，其餘音源依序分給還沒有音源的車。
pub(crate) fn assign_slots(current: &[Option<u64>], wanted: &[u64]) -> Vec<Option<u64>> {
    let mut next: Vec<Option<u64>> = current
        .iter()
        .map(|c| c.filter(|id| wanted.contains(id)))
        .collect();
    let waiting: Vec<u64> = wanted
        .iter()
        .copied()
        .filter(|id| !next.contains(&Some(*id)))
        .collect();
    let mut waiting = waiting.into_iter();
    for slot in &mut next {
        if slot.is_none() {
            *slot = waiting.next();
        }
    }
    next
}

// ---- Bevy 外掛 ----

/// 合成好的各種聲音。
#[derive(Resource)]
struct SfxBank {
    ambience: Handle<Synth>,
    engine: Handle<Synth>,
    beep: (Handle<Synth>, f32),
    horn: (Handle<Synth>, f32),
    crash: (Handle<Synth>, f32),
    ui_move: (Handle<Synth>, f32),
    ui_confirm: (Handle<Synth>, f32),
}

impl SfxBank {
    fn new(assets: &mut Assets<Synth>) -> Self {
        let mut one = |s: Vec<f32>| {
            let s = Synth::new(s);
            let secs = s.secs();
            (assets.add(s), secs)
        };
        let beep = one(beep());
        let horn = one(horn());
        let crash = one(crash());
        let ui_move = one(ui_move());
        let ui_confirm = one(ui_confirm());
        SfxBank {
            ambience: assets.add(Synth::new(ambience())),
            engine: assets.add(Synth::new(engine())),
            beep,
            horn,
            crash,
            ui_move,
            ui_confirm,
        }
    }

    /// 單次音效的聲音與長度。
    fn one_shot(&self, kind: SoundKind) -> Option<&(Handle<Synth>, f32)> {
        match kind {
            SoundKind::Beep => Some(&self.beep),
            SoundKind::Horn => Some(&self.horn),
            SoundKind::Crash => Some(&self.crash),
            SoundKind::UiMove => Some(&self.ui_move),
            SoundKind::UiConfirm => Some(&self.ui_confirm),
            SoundKind::Ambience | SoundKind::Engine => None,
        }
    }
}

/// 音效外掛；要有 AssetPlugin。Bevy 的 AudioPlugin 在時（要先加）真的出聲，不在時只產生、移除實體。
pub fn plugin(app: &mut App) {
    if app.is_plugin_added::<AudioPlugin>() {
        app.add_audio_source::<Synth>();
    } else {
        app.init_asset::<Synth>();
    }
    let bank = SfxBank::new(&mut app.world_mut().resource_mut::<Assets<Synth>>());
    app.insert_resource(bank)
        .add_message::<DriverShout>()
        .add_message::<UiSound>()
        .add_systems(OnEnter(AppState::Dead), crash_on_death)
        .add_systems(
            Update,
            (
                (
                    silence_at_zero.run_if(resource_changed::<SettingsRes>),
                    ambience_loop,
                    engine_voices.after(SimStep),
                )
                    .chain(),
                add_listener,
                signal_beeps
                    .after(SimStep)
                    .run_if(in_state(AppState::Playing)),
                horn_on_shout,
                ui_sounds.after(crate::settings_menu::settings_keys),
                expire_one_shots,
            ),
        );
}

/// 設定的音量（0–1）。
fn master(settings: &SettingsRes) -> f32 {
    settings.0.volume as f32 / 100.0
}

/// 播一次音效；音量 0 時不產生實體。
fn play(commands: &mut Commands, bank: &SfxBank, settings: &SettingsRes, kind: SoundKind) {
    let m = master(settings);
    if m <= 0.0 {
        return;
    }
    let Some((handle, secs)) = bank.one_shot(kind) else {
        return;
    };
    commands.spawn((
        Sfx(kind),
        Lifetime(secs + 0.25),
        AudioPlayer(handle.clone()),
        PlaybackSettings::ONCE.with_volume(Volume::Linear(kind.gain() * m)),
    ));
}

/// 播完的單次音效移除。
fn expire_one_shots(
    mut commands: Commands,
    time: Res<Time<Real>>,
    mut shots: Query<(Entity, &mut Lifetime)>,
) {
    let dt = time.delta_secs();
    for (e, mut life) in &mut shots {
        life.0 -= dt;
        if life.0 <= 0.0 {
            commands.entity(e).despawn();
        }
    }
}

/// 音量調到 0：正在播的全部移除（循環音在音量回來時重新產生）。
fn silence_at_zero(
    mut commands: Commands,
    settings: Res<SettingsRes>,
    sounds: Query<Entity, With<Sfx>>,
) {
    if master(&settings) <= 0.0 {
        for e in &sounds {
            commands.entity(e).despawn();
        }
    }
}

/// 城市底噪：一直循環；音量改了就跟著改。
fn ambience_loop(
    mut commands: Commands,
    bank: Res<SfxBank>,
    settings: Res<SettingsRes>,
    mut loops: Query<(&Sfx, Option<&mut AudioSink>)>,
) {
    let m = master(&settings);
    if m <= 0.0 {
        return;
    }
    let volume = Volume::Linear(SoundKind::Ambience.gain() * m);
    let mut found = false;
    for (sfx, sink) in &mut loops {
        if sfx.0 != SoundKind::Ambience {
            continue;
        }
        found = true;
        if let Some(mut sink) = sink
            && settings.is_changed()
        {
            sink.set_volume(volume);
        }
    }
    if !found {
        commands.spawn((
            Sfx(SoundKind::Ambience),
            AudioPlayer(bank.ambience.clone()),
            PlaybackSettings::LOOP.with_volume(volume),
        ));
    }
}

/// 第一人稱鏡頭就是聽者。
fn add_listener(
    mut commands: Commands,
    cams: Query<Entity, (With<PlayerCamera>, Without<SpatialListener>)>,
) {
    for e in &cams {
        commands.entity(e).insert(SpatialListener::new(EAR_GAP));
    }
}

/// 引擎聲：ENGINE_VOICES 個循環音源分給離聽者最近的車，位置跟著車、音高跟著車速。
/// 車流停著（暫停、死亡、過關、從暫停進的設定）時全部靜音。
#[allow(clippy::type_complexity)]
fn engine_voices(
    mut commands: Commands,
    bank: Res<SfxBank>,
    settings: Res<SettingsRes>,
    state: Res<State<AppState>>,
    world: Res<SimWorld>,
    ears: Query<&GlobalTransform, With<PlayerCamera>>,
    mut slots: Query<(
        &mut EngineSlot,
        &mut Transform,
        Option<&mut SpatialAudioSink>,
    )>,
) {
    let m = master(&settings);
    if m <= 0.0 {
        return;
    }
    if slots.is_empty() {
        for _ in 0..ENGINE_VOICES {
            commands.spawn((
                Sfx(SoundKind::Engine),
                EngineSlot(None),
                Transform::from_translation(ground_to_world(PARKED, 0.0)),
                AudioPlayer(bank.engine.clone()),
                PlaybackSettings::LOOP
                    .with_volume(Volume::SILENT)
                    .with_spatial(true)
                    .with_spatial_scale(SpatialScale::new(SPATIAL_SCALE)),
            ));
        }
        return;
    }
    let w = &world.0;
    let running = match state.get() {
        AppState::Playing => true,
        AppState::Paused => false,
        _ => w.ped.pos == PARKED,
    };
    let wanted: Vec<u64> = if running {
        let ear = ears
            .iter()
            .next()
            .map(|g| g.translation())
            .unwrap_or_else(|| ground_to_world(w.ped.pos, 1.6));
        engine_candidates(&w.vehicles, ear)
    } else {
        Vec::new()
    };
    let current: Vec<Option<u64>> = slots.iter().map(|(s, _, _)| s.0).collect();
    let next = assign_slots(&current, &wanted);
    for ((mut slot, mut t, sink), id) in slots.iter_mut().zip(next) {
        slot.0 = id;
        let vehicle = id.and_then(|id| w.vehicles.iter().find(|v| v.id == id));
        if let Some(v) = vehicle {
            t.translation = ground_to_world(v.obb().center, ENGINE_HEIGHT);
        }
        let Some(mut sink) = sink else {
            continue;
        };
        match vehicle {
            Some(v) => {
                sink.set_speed(engine_rate(v.kind, v.speed));
                sink.set_volume(Volume::Linear(
                    SoundKind::Engine.gain() * m * engine_gain(v.speed),
                ));
            }
            None => sink.set_volume(Volume::SILENT),
        }
    }
}

/// 行人號誌聲：綠燈每秒嗶一下，閃綠每秒四下。只在遊玩中響；開新一局時從新的時間算起。
fn signal_beeps(
    mut commands: Commands,
    bank: Res<SfxBank>,
    settings: Res<SettingsRes>,
    world: Res<SimWorld>,
    round: Res<Round>,
    mut last: Local<f32>,
) {
    let now = world.0.time;
    let prev = std::mem::replace(&mut *last, now);
    if round.is_changed() {
        return;
    }
    if beep_due(world.0.ped_light(), prev, now) {
        play(&mut commands, &bank, &settings, SoundKind::Beep);
    }
}

/// 駕駛罵人的那一刻按喇叭。
fn horn_on_shout(
    mut commands: Commands,
    bank: Res<SfxBank>,
    settings: Res<SettingsRes>,
    mut shouts: MessageReader<DriverShout>,
) {
    for _ in shouts.read() {
        play(&mut commands, &bank, &settings, SoundKind::Horn);
    }
}

/// 進死亡畫面時播一次撞擊聲。
fn crash_on_death(mut commands: Commands, bank: Res<SfxBank>, settings: Res<SettingsRes>) {
    play(&mut commands, &bank, &settings, SoundKind::Crash);
}

/// 介面音：各畫面真的處理了按鍵時寫入 UiSound，這裡依種類發聲。
/// 排在設定選單之後：調音量時用調整後的音量。
fn ui_sounds(
    mut commands: Commands,
    bank: Res<SfxBank>,
    settings: Res<SettingsRes>,
    mut sounds: MessageReader<UiSound>,
) {
    for s in sounds.read() {
        let kind = match s {
            UiSound::Move => SoundKind::UiMove,
            UiSound::Confirm => SoundKind::UiConfirm,
        };
        play(&mut commands, &bank, &settings, kind);
    }
}

/// 要發引擎聲的車：離耳朵最近的 ENGINE_VOICES 台。停在格子裡、引擎沒發動的車（Phase::Parked）不算，
/// 不然第 9 關一排停著的車會佔掉聲道，蓋掉倒車與開走的車。
fn engine_candidates(vehicles: &[Vehicle], ear: Vec3) -> Vec<u64> {
    let mut near: Vec<(f32, u64)> = vehicles
        .iter()
        .filter(|v| !matches!(v.phase, Phase::Parked { .. }))
        .map(|v| {
            let c = v.obb().center;
            (
                ground_to_world(c, ENGINE_HEIGHT).distance_squared(ear),
                v.id,
            )
        })
        .collect();
    near.sort_by(|a, b| a.0.total_cmp(&b.0));
    near.iter().take(ENGINE_VOICES).map(|(_, id)| *id).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 第 9 關開局一排車都停著：引擎聲不挑停著的車；有一台開始倒車就挑它。
    #[test]
    fn parked_cars_take_no_engine_voice() {
        let i = (0..stay_alive_core::level::level_count())
            .find(|&i| stay_alive_core::level::level_number_at(i) == Some(9))
            .expect("要有第 9 關");
        let mut w = crate::sim_plugin::new_world(i, 0);
        let ear = ground_to_world(w.ped.pos, 1.6);
        assert!(w.vehicles.len() > ENGINE_VOICES);
        assert!(engine_candidates(&w.vehicles, ear).is_empty());
        w.vehicles[3].phase = Phase::Reversing { hold: 1.0 };
        assert_eq!(engine_candidates(&w.vehicles, ear), vec![w.vehicles[3].id]);
    }

    /// Goertzel：樣本在頻率 freq 上的振幅（約略等於該頻率正弦波的振幅）。
    fn magnitude(samples: &[f32], freq: f32) -> f32 {
        let w = TAU * freq / RATE as f32;
        let coeff = 2.0 * w.cos();
        let (mut s1, mut s2) = (0.0f32, 0.0f32);
        for &x in samples {
            let s0 = x + coeff * s1 - s2;
            s2 = s1;
            s1 = s0;
        }
        let power = s1 * s1 + s2 * s2 - coeff * s1 * s2;
        2.0 * power.max(0.0).sqrt() / samples.len() as f32
    }

    fn peak(samples: &[f32]) -> f32 {
        samples.iter().fold(0.0f32, |m, x| m.max(x.abs()))
    }

    fn secs(samples: &[f32]) -> f32 {
        samples.len() as f32 / RATE as f32
    }

    #[test]
    fn tone_has_expected_length_and_peak() {
        let t = tone(440.0, 0.5, 0.8);
        assert_eq!(t.len(), (0.5 * RATE as f32) as usize);
        let p = peak(&t);
        assert!((0.75..=0.8).contains(&p), "peak = {p}");
        // 頭尾淡入淡出，不會喀一聲。
        assert!(t[0].abs() < 0.01 && t[t.len() - 1].abs() < 0.05);
        assert!((magnitude(&t, 440.0) - 0.8).abs() < 0.1);
    }

    #[test]
    fn horn_is_two_tone() {
        let h = horn();
        assert!((secs(&h) - 0.6).abs() < 0.01, "長度 {}", secs(&h));
        let low = magnitude(&h, HORN_LOW);
        let high = magnitude(&h, HORN_HIGH);
        let between = magnitude(&h, (HORN_LOW + HORN_HIGH) / 2.0);
        assert!(low > 0.1 && high > 0.1, "low = {low}, high = {high}");
        assert!(
            between < low / 5.0 && between < high / 5.0,
            "between = {between}"
        );
        assert!(peak(&h) <= 1.0);
    }

    #[test]
    fn engine_pitch_rises_with_speed() {
        for kind in [VehicleKind::Car, VehicleKind::Scooter, VehicleKind::Bus] {
            let idle = engine_rate(kind, 0.0);
            let slow = engine_rate(kind, 5.0);
            let fast = engine_rate(kind, 12.0);
            assert!(
                idle > 0.0 && idle < slow && slow < fast,
                "{kind:?}: {idle} {slow} {fast}"
            );
        }
        // 機車比汽車高頻，公車最低。
        for v in [0.0, 6.0, 12.0] {
            assert!(engine_rate(VehicleKind::Scooter, v) > engine_rate(VehicleKind::Car, v));
            assert!(engine_rate(VehicleKind::Bus, v) < engine_rate(VehicleKind::Car, v));
        }
        assert!(engine_gain(0.0) < engine_gain(10.0) && engine_gain(30.0) <= 1.0);
    }

    #[test]
    fn loops_are_seamless() {
        for (name, s) in [("engine", engine()), ("ambience", ambience())] {
            assert!(!s.is_empty(), "{name} 是空的");
            // 尾巴接回開頭的落差不比相鄰兩個樣本的一般落差大。
            let jump = (s[0] - s[s.len() - 1]).abs();
            let typical = s
                .windows(2)
                .map(|w| (w[1] - w[0]).abs())
                .fold(0.0f32, f32::max);
            assert!(
                jump <= typical + 1e-4,
                "{name}: jump = {jump}, max step = {typical}"
            );
            assert!(peak(&s) <= 1.0, "{name} 超出範圍");
        }
    }

    #[test]
    fn one_shots_are_short_and_in_range() {
        for (name, s, max) in [
            ("beep", beep(), 0.2),
            ("crash", crash(), 1.5),
            ("ui_move", ui_move(), 0.2),
            ("ui_confirm", ui_confirm(), 0.3),
        ] {
            assert!(!s.is_empty(), "{name} 是空的");
            assert!(secs(&s) <= max, "{name} 長 {} 秒", secs(&s));
            assert!(
                peak(&s) <= 1.0 && peak(&s) > 0.1,
                "{name} peak = {}",
                peak(&s)
            );
        }
    }

    #[test]
    fn signal_beep_rate_follows_light() {
        let count = |light: PedLight| {
            let mut n = 0;
            let mut prev = 3.0;
            for i in 1..=600 {
                let now = 3.0 + i as f32 / 60.0;
                if beep_due(light, prev, now) {
                    n += 1;
                }
                prev = now;
            }
            n
        };
        // 10 秒：綠燈每秒一下，閃綠每秒四下，紅燈與沒有號誌不響。
        assert_eq!(count(PedLight::Green), 10);
        assert_eq!(count(PedLight::Flashing), 40);
        assert_eq!(count(PedLight::Red), 0);
        assert_eq!(count(PedLight::Off), 0);
        // 時間沒走（例如同一幀）不響。
        assert!(!beep_due(PedLight::Green, 5.0, 5.0));
    }

    #[test]
    fn engine_voices_keep_their_vehicle() {
        // 原本分到 7 的音源繼續跟 7；不再需要的 3 讓出來給新的 9。
        let next = assign_slots(&[Some(3), Some(7), None], &[7, 9]);
        assert_eq!(next, vec![Some(9), Some(7), None]);
        // 想要的比音源多：只分得到音源數那麼多台。
        let next = assign_slots(&[None, None], &[1, 2, 3]);
        assert_eq!(next, vec![Some(1), Some(2)]);
        assert_eq!(assign_slots(&[Some(1)], &[]), vec![None]);
    }

    #[test]
    fn decoder_plays_every_sample_once() {
        let s = Synth::new(vec![0.1, -0.2, 0.3]);
        let d = s.decoder();
        assert_eq!(d.channels().get(), 1);
        assert_eq!(d.sample_rate().get(), RATE);
        assert_eq!(d.collect::<Vec<_>>(), vec![0.1, -0.2, 0.3]);
    }
}
