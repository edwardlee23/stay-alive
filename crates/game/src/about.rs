//! 關於數據頁：列出遊戲用到的每一筆真實數據與來源，三筆一頁。

use crate::UiFont;
use crate::audio::UiSound;
use crate::screens::{DIM, line, line_with, overlay};
use crate::sim_plugin::Facts;
use crate::state::AppState;
use crate::text;
use bevy::prelude::*;
use stay_alive_core::facts::Fact;

/// 每頁幾筆數據。
pub const ABOUT_PER_PAGE: usize = 3;

/// 目前翻到第幾頁（0 起算）。離開關於頁時歸零，每次進入都從第 1 頁開始。
#[derive(Resource, Default, Debug, Clone, Copy, PartialEq, Eq)]
pub struct AboutPage(pub usize);

/// n 筆數據要幾頁，至少 1 頁。
pub fn about_pages(n: usize) -> usize {
    n.div_ceil(ABOUT_PER_PAGE).max(1)
}

/// 第 page 頁（0 起算）的數據；超出範圍回空。
pub(crate) fn page_facts(facts: &[Fact], page: usize) -> &[Fact] {
    let start = (page * ABOUT_PER_PAGE).min(facts.len());
    let end = (start + ABOUT_PER_PAGE).min(facts.len());
    &facts[start..end]
}

/// 按鍵與頁碼：只放邏輯，無頭測試也能跑（由 SimPlugin 掛上）。
pub(crate) fn plugin(app: &mut App) {
    app.init_resource::<AboutPage>()
        .init_resource::<ButtonInput<KeyCode>>()
        .add_message::<UiSound>()
        .add_systems(
            Update,
            (
                title_about_key.run_if(in_state(AppState::Title)),
                about_keys.run_if(in_state(AppState::About)),
            ),
        )
        // 離開時歸零：下次進入時 spawn_about 一定讀到第 1 頁，不必在進入後再重畫一次。
        .add_systems(OnExit(AppState::About), reset_page);
}

/// 畫面層：關於頁的內容。
pub(crate) fn ui_plugin(app: &mut App) {
    app.add_systems(OnEnter(AppState::About), spawn_about)
        .add_systems(
            Update,
            respawn_about
                .run_if(in_state(AppState::About))
                .run_if(resource_changed::<AboutPage>),
        );
}

fn reset_page(mut page: ResMut<AboutPage>) {
    page.0 = 0;
}

fn title_about_key(
    keys: Res<ButtonInput<KeyCode>>,
    mut ui: MessageWriter<UiSound>,
    mut next: ResMut<NextState<AppState>>,
) {
    if keys.just_pressed(KeyCode::KeyI) {
        ui.write(UiSound::Confirm);
        next.set(AppState::About);
    }
}

/// ←→（A/D）翻頁、Esc 回標題。
fn about_keys(
    keys: Res<ButtonInput<KeyCode>>,
    facts: Res<Facts>,
    mut page: ResMut<AboutPage>,
    mut ui: MessageWriter<UiSound>,
    mut next: ResMut<NextState<AppState>>,
) {
    let last = about_pages(facts.0.facts.len()) - 1;
    if keys.just_pressed(KeyCode::Escape) {
        ui.write(UiSound::Move);
        next.set(AppState::Title);
    } else if keys.any_just_pressed([KeyCode::ArrowLeft, KeyCode::KeyA]) {
        ui.write(UiSound::Move);
        page.set_if_neq(AboutPage(page.0.saturating_sub(1)));
    } else if keys.any_just_pressed([KeyCode::ArrowRight, KeyCode::KeyD]) {
        ui.write(UiSound::Move);
        page.set_if_neq(AboutPage((page.0 + 1).min(last)));
    }
}

#[derive(Component)]
struct AboutRoot;

fn spawn_about(mut commands: Commands, font: Res<UiFont>, facts: Res<Facts>, page: Res<AboutPage>) {
    let (mut node, bg) = overlay(0.96);
    node.row_gap = px(10);
    // 從上緣排起：最後一頁數據較少時，標題與內容不會因置中而跳動。
    node.justify_content = JustifyContent::FlexStart;
    node.padding = UiRect::axes(px(32), px(12));
    commands
        .spawn((DespawnOnExit(AppState::About), AboutRoot, node, bg))
        .with_children(|p| fill_page(p, &font, &facts.0.facts, page.0));
}

/// 翻頁：清掉舊內容，重畫這一頁。
fn respawn_about(
    mut commands: Commands,
    font: Res<UiFont>,
    facts: Res<Facts>,
    page: Res<AboutPage>,
    root: Query<Entity, With<AboutRoot>>,
) {
    for e in &root {
        commands
            .entity(e)
            .despawn_children()
            .with_children(|p| fill_page(p, &font, &facts.0.facts, page.0));
    }
}

fn fill_page(p: &mut ChildSpawnerCommands, font: &UiFont, facts: &[Fact], page: usize) {
    p.spawn(line(font, text::ABOUT_TITLE, 44.0, Color::WHITE));
    p.spawn(line(font, text::ABOUT_NOTE, 20.0, DIM));
    for f in page_facts(facts, page) {
        p.spawn(line(font, f.text.clone(), 22.0, Color::WHITE));
        p.spawn(line(
            font,
            text::fill(text::SOURCE, &[&f.source_name, &f.period, &f.verified_on]),
            16.0,
            DIM,
        ));
        // 網址不折行：在斜線處斷開會看不出是同一個網址。
        p.spawn(line_with(
            font,
            f.display_url(),
            14.0,
            DIM,
            LineBreak::NoWrap,
        ));
    }
    p.spawn(line(
        font,
        text::fill(
            text::ABOUT_PAGE,
            &[
                &(page + 1).to_string(),
                &about_pages(facts.len()).to_string(),
            ],
        ),
        22.0,
        Color::srgb(1.0, 0.85, 0.3),
    ));
}

#[cfg(test)]
mod tests {
    use super::*;
    use stay_alive_core::facts::{FACTS_TOML, load_factbook};

    fn about_app() -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, bevy::state::app::StatesPlugin))
            .init_state::<AppState>()
            .insert_resource(UiFont(Handle::default()))
            .insert_resource(Facts(load_factbook(FACTS_TOML).unwrap()))
            .add_plugins((plugin, ui_plugin));
        app.update();
        app
    }

    fn press(app: &mut App, key: KeyCode) {
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(key);
        app.update();
        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keys.release(key);
        keys.clear();
        app.update();
    }

    /// 關於頁根節點的子節點數（標題、說明、每筆 3 行、頁碼）。
    fn root_children(app: &mut App) -> usize {
        let w = app.world_mut();
        let mut q = w.query_filtered::<&Children, With<AboutRoot>>();
        let roots: Vec<usize> = q.iter(w).map(|c| c.len()).collect();
        assert_eq!(roots.len(), 1, "應該只有一個關於頁根節點");
        roots[0]
    }

    /// 關於頁根節點各子節點的文字，依畫面順序。
    fn root_texts(app: &mut App) -> Vec<String> {
        let w = app.world_mut();
        let mut roots = w.query_filtered::<&Children, With<AboutRoot>>();
        let kids: Vec<Entity> = roots.single(w).expect("一個根節點").iter().collect();
        kids.into_iter()
            .map(|e| w.get::<Text>(e).expect("每個子節點都是文字").0.clone())
            .collect()
    }

    /// 這一頁畫面上的內容要對：頁碼文字、第一筆數據文字、子節點數。
    fn assert_page_shown(app: &mut App, page: usize, why: &str) {
        let book = load_factbook(FACTS_TOML).unwrap();
        let texts = root_texts(app);
        let want_page = text::fill(
            text::ABOUT_PAGE,
            &[
                &(page + 1).to_string(),
                &about_pages(book.facts.len()).to_string(),
            ],
        );
        assert_eq!(texts.last(), Some(&want_page), "{why}：頁碼");
        let first = &page_facts(&book.facts, page)[0];
        assert_eq!(texts[2], first.text, "{why}：第一筆數據");
        assert_eq!(texts.len(), expected_children(page), "{why}：子節點數");
    }

    fn expected_children(page: usize) -> usize {
        let book = load_factbook(FACTS_TOML).unwrap();
        3 + 3 * page_facts(&book.facts, page).len()
    }

    /// 翻頁重畫：每頁的內容都完整換成該頁的數據，不會疊在一起；離開再進來回到第 1 頁。
    #[test]
    fn paging_redraws_each_page() {
        let n = load_factbook(FACTS_TOML).unwrap().facts.len();
        let last = about_pages(n) - 1;
        assert!(last >= 1, "測試要至少兩頁數據");
        let mut app = about_app();
        app.world_mut()
            .resource_mut::<NextState<AppState>>()
            .set(AppState::About);
        app.update();
        app.update();
        assert_eq!(root_children(&mut app), expected_children(0));
        assert_page_shown(&mut app, 0, "第 1 頁");
        for page in 1..=last {
            press(&mut app, KeyCode::ArrowRight);
            assert_eq!(app.world().resource::<AboutPage>().0, page);
            assert_eq!(
                root_children(&mut app),
                expected_children(page),
                "第 {page} 頁"
            );
            assert_page_shown(&mut app, page, &format!("第 {} 頁", page + 1));
        }
        press(&mut app, KeyCode::ArrowLeft);
        assert_eq!(root_children(&mut app), expected_children(last - 1));
        assert_page_shown(&mut app, last - 1, "往回翻");
        // 停在後面的頁離開，再進來要是第 1 頁。
        press(&mut app, KeyCode::Escape);
        app.world_mut()
            .resource_mut::<NextState<AppState>>()
            .set(AppState::About);
        app.update();
        app.update();
        assert_eq!(app.world().resource::<AboutPage>().0, 0);
        assert_eq!(root_children(&mut app), expected_children(0));
        assert_page_shown(&mut app, 0, "重新進入");
    }

    #[test]
    fn about_pages_fit() {
        assert_eq!(about_pages(0), 1);
        assert_eq!(about_pages(3), 1);
        assert_eq!(about_pages(4), 2);
    }

    #[test]
    fn pages_cover_every_fact_once() {
        let book = load_factbook(FACTS_TOML).unwrap();
        let n = book.facts.len();
        let mut ids = Vec::new();
        for p in 0..about_pages(n) {
            ids.extend(page_facts(&book.facts, p).iter().map(|f| f.id.clone()));
        }
        let all: Vec<String> = book.facts.iter().map(|f| f.id.clone()).collect();
        assert_eq!(ids, all);
    }
}
