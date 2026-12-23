use super::*;
use crate::menu;
use crate::update::{self, Status};
use tenbar::layout;
use tenbar::model::{Edge, Search, Shortcut, WinKey};

#[derive(Clone)]
pub(super) enum Kind {
    Hidden,
    Step(setup::StepRow),
    Section,
    Text,
    Link(Operation),
    Switch(bool, Operation),
    Choice(Vec<(String, Command)>, usize),
    Indicator {
        icon: Source,
        on: bool,
        op: Operation,
        index: Option<usize>,
    },
}
#[derive(Clone)]
pub(super) struct Row {
    pub title: String,
    pub hint: String,
    pub kind: Kind,
    pub disabled: bool,
}
impl Row {
    pub(super) fn new(s: impl Into<String>, kind: Kind) -> Self {
        Self {
            title: s.into(),
            hint: String::new(),
            kind,
            disabled: false,
        }
    }
    pub(super) fn hint(mut self, s: impl Into<String>) -> Self {
        self.hint = s.into();
        self
    }
    pub(super) fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
    pub(super) fn section(s: impl Into<String>) -> Self {
        Self::new(s, Kind::Section)
    }
    pub(super) fn text(s: impl Into<String>) -> Self {
        Self::new(s, Kind::Text)
    }
    fn link(s: &str, hit: Hit) -> Self {
        Self::new(s, Kind::Link(Operation::Run(Command::Action(hit))))
    }
    fn open(page: Page) -> Self {
        Self::new(page.info().0, Kind::Link(Operation::Go(page)))
    }
    fn switch(s: &str, on: bool, k: OptionKey) -> Self {
        Self::new(
            s,
            Kind::Switch(on, Operation::Run(Command::Action(Hit::Toggle(k)))),
        )
    }
    fn choice(s: &str, mut choices: Vec<(String, Command, bool)>) -> Self {
        let selected = choices.iter().position(|a| a.2).unwrap_or(0);
        let list = choices.drain(..).map(|(name, c, _)| (name, c)).collect();
        Self::new(s, Kind::Choice(list, selected))
    }
    pub fn operation(&self) -> Option<Operation> {
        if self.disabled {
            return None;
        }
        match &self.kind {
            Kind::Link(op) | Kind::Switch(_, op) | Kind::Indicator { op, .. } => Some(op.clone()),
            _ => None,
        }
    }
    pub fn active(&self) -> bool {
        !self.disabled && !matches!(self.kind, Kind::Section | Kind::Text | Kind::Hidden)
    }
}

fn bar_size(c: &tenbar::model::Config, screen: Rect) -> Row {
    if !c.edge.vertical() {
        let max = layout::max_rows(c, screen);
        let mut rows: Vec<_> = (1..=max)
            .map(|n| (format!("{n} 段"), Command::BarRows(n), n == c.bar_rows))
            .collect();
        if c.bar_rows > max {
            rows.push((
                format!("{} 段（この画面では {max} 段）", c.bar_rows),
                Command::BarRows(c.bar_rows),
                true,
            ));
        }
        return Row::choice("タスク バーの段数", rows);
    }
    let min = layout::minimum_width(c) as u16;
    let max = layout::max_width(c, screen) as u16;
    let mut widths = vec![
        0,
        64,
        80,
        96,
        112,
        128,
        160,
        192,
        224,
        256,
        320,
        384,
        448,
        512,
        max,
        c.vertical_width,
    ];
    widths.sort_unstable();
    widths.dedup();
    Row::choice(
        "タスク バーの幅",
        widths
            .into_iter()
            .filter(|&w| w == 0 || w == c.vertical_width || (w > min && w <= max))
            .map(|w| {
                let label = if w == 0 {
                    format!("標準（{min} pt）")
                } else if !(min..=max).contains(&w) {
                    format!("{w} pt（この画面では {} pt）", w.clamp(min, max))
                } else {
                    format!("{w} pt")
                };
                (label, Command::VerticalWidth(w), w == c.vertical_width)
            })
            .collect(),
    )
}

#[test]
fn size_choices_use_the_selected_edge_and_keep_custom_saved_values() {
    let screen = r(-1200., 0., 1200., 800.);
    for edge in [Edge::Top, Edge::Bottom, Edge::Left, Edge::Right] {
        let c = tenbar::model::Config {
            edge,
            bar_rows: 12,
            vertical_width: 133,
            ..Default::default()
        };
        let Kind::Choice(items, selected) = bar_size(&c, screen).kind else {
            panic!()
        };
        if edge.vertical() {
            assert!(matches!(items[selected].1, Command::VerticalWidth(133)));
            assert!(matches!(items[0].1, Command::VerticalWidth(0)));
            assert!(
                items
                    .iter()
                    .any(|(_, cmd)| matches!(cmd, Command::VerticalWidth(96)))
            );
            assert!(matches!(
                items.last().unwrap().1,
                Command::VerticalWidth(600)
            ));
        } else {
            assert!(matches!(items[selected].1, Command::BarRows(12)));
            assert!(matches!(items[1].1, Command::BarRows(2)));
            assert_eq!(items.len(), 11);
        }
    }
}

impl Preferences {
    pub(super) fn content(&self, b: &Bar) -> Vec<Row> {
        let mut rows = self.find_rows(b);
        if b.store.dirty {
            rows.insert(
                0,
                Row::new(
                    "変更は未保存です。空き容量を確認して保存を再試行",
                    Kind::Link(Operation::Run(Command::RetrySave)),
                ),
            );
        } else if self.page == Page::Setup {
            // Reserve a slot so save failures can't shift a pressed button.
            rows.insert(0, Row::new("", Kind::Hidden));
        }
        rows
    }
    fn find_rows(&self, b: &Bar) -> Vec<Row> {
        if self.filter.trim().is_empty() {
            return self.page_rows(b, self.page);
        }
        let clean = |text: &str| {
            tenbar::model::search_text(text)
                .split_whitespace()
                .collect::<String>()
                .replace("とれー", "とれい")
        };
        let q = clean(&self.filter);
        let mut rows = vec![];
        let mut used = std::collections::HashSet::new();
        for page in Page::SIDE {
            let (title, _, hint) = page.info();
            if page == Page::Update
                && clean("更新 自動更新 アップデート 今すぐ確認 再起動して更新 バージョン update")
                    .contains(&q)
            {
                // Show the page with the status and manual restart warning.
                rows.push(Row::open(page));
                continue;
            }
            let all = clean(title) == q;
            let mut matches: Vec<_> = self
                .page_rows(b, page)
                .into_iter()
                .filter(|row| {
                    if !row.active() {
                        return false;
                    }
                    if let Kind::Choice(items, _) = &row.kind
                        && items.iter().any(|(s, _)| clean(s).contains(&q))
                    {
                        return true;
                    }
                    all || clean(&row.title).contains(&q) || clean(&row.hint).contains(&q)
                })
                .filter(|row| used.insert(row.title.clone()))
                .collect();
            if matches.is_empty()
                && clean(&format!("{title} {hint}")).contains(&q)
                && used.insert(title.into())
            {
                matches.push(Row::open(page));
            }
            if !matches.is_empty() {
                rows.push(Row::section(title));
                rows.append(&mut matches);
            }
        }
        // Link matching item names to the two distinct notification pages.
        // Do not mix an enable switch and a placement switch into one list.
        let mut links = vec![];
        if b.config.tray.iter().any(|e| {
            clean(&b.indicator_name(&e.source)).contains(&q)
                || clean(&e.source.label()).contains(&q)
        }) {
            for page in [Page::Icons, Page::System] {
                if used.insert(page.info().0.into()) {
                    links.push(Row::open(page));
                }
            }
        }
        if !links.is_empty() {
            if !rows.iter().any(|row| row.title == Page::Area.info().0) {
                rows.push(Row::section(Page::Area.info().0));
            }
            rows.append(&mut links);
        }
        if rows.is_empty() {
            rows.push(Row::text("一致する設定が見つかりませんでした。"));
            rows.push(Row::text(
                "「時計」「プレビュー」「キー」などを試してください。",
            ));
        }
        rows
    }
    fn page_rows(&self, b: &Bar, page: Page) -> Vec<Row> {
        use OptionKey::*;
        let c = &b.config;
        let search = || {
            Row::choice(
                "タスク バーの検索",
                [
                    ("検索ボックスを表示", Search::Box),
                    ("検索アイコンを表示", Search::Icon),
                    ("表示しない", Search::Off),
                ]
                .into_iter()
                .map(|(s, v)| (s.into(), Command::Search(v), c.search == v))
                .collect(),
            )
        };
        let status = |v| if v { "許可済み" } else { "未許可" };
        match page {
            Page::Home => vec![],
            Page::Update => {
                let status = b.updates.status;
                let disabled = matches!(status, Status::Disabled(_));
                let mut rows = vec![
                    Row::section(format!("TenBar　v{}", update::CURRENT)),
                    Row::text(status.label()),
                ];
                if let Some(version) = b.updates.ready_version() {
                    if b.updates.automatic_paused() {
                        rows.push(Row::text(format!(
                            "v{version} の自動適用は 3 回失敗したため、次の起動まで停止します。"
                        )));
                    }
                    rows.push(Row::new(
                        "再起動して更新",
                        Kind::Link(Operation::ApplyUpdate),
                    ));
                    rows.push(Row::text(
                        "更新中は元の音量に戻り、再起動後に保存した音量と消音を戻します。",
                    ));
                }
                rows.extend([
                    Row::new("今すぐ確認", Kind::Link(Operation::CheckUpdate))
                        .disabled(!b.updates.can_check()),
                    Row::section("自動更新"),
                    Row::new(
                        "TenBar を自動的に更新する",
                        Kind::Switch(c.auto_update && !disabled, Operation::AutoUpdate),
                    )
                    .disabled(disabled),
                ]);
                if disabled {
                    rows.push(Row::text(
                        "手動で更新するには、TenBar を終了し、配布版を「アプリケーション」に入れます。",
                    ));
                } else if c.auto_update {
                    rows.push(Row::text(
                        "起動後と約 1 日ごとに確認し、新しい版をダウンロードします。",
                    ));
                    if !b.updates.automatic_paused() {
                        rows.push(Row::text(
                            "設定を閉じてバーを 3 分間使わないと、TenBar だけが再起動します。",
                        ));
                    }
                } else {
                    rows.push(Row::text(
                        "「今すぐ確認」を押したときだけ確認・ダウンロードします。",
                    ));
                    rows.push(Row::text(
                        "準備ができたら「再起動して更新」を押してください。",
                    ));
                }
                rows.extend([
                    Row::section("配布元"),
                    Row::link("GitHub で配布版を開く ↗", Hit::Url(update::RELEASES)),
                    Row::text("更新の確認時に TenBar の版を送ります。設定や利用状況は送りません。"),
                ]);
                rows
            }
            Page::Taskbar => {
                let positions = [
                    ("左", Edge::Left),
                    ("上", Edge::Top),
                    ("右", Edge::Right),
                    ("下", Edge::Bottom),
                ];
                let mut displays = vec![(
                    "メイン ディスプレイ".into(),
                    Command::Display(0),
                    c.display == 0,
                )];
                if !b.demo {
                    displays.extend(
                        mac::screens()
                            .into_iter()
                            .map(|(id, name, _)| (name, Command::Display(id), id == c.display)),
                    );
                }
                if c.display != 0 && !displays.iter().any(|v| v.2) {
                    displays.push((
                        "未接続のディスプレイ".into(),
                        Command::Display(c.display),
                        true,
                    ));
                }
                let mut rows = vec![
                    Row::switch(
                        "タスク バーを自動的に隠す（画面の端で表示）",
                        c.auto_hide,
                        Auto,
                    ),
                    Row::switch(
                        "フルスクリーン時はタスク バーを隠す",
                        c.hide_fullscreen,
                        Fullscreen,
                    ),
                    Row::switch("小さいタスク バー ボタンを使う", c.small, Small),
                    Row::switch(
                        "タスク バーの端にマウスを合わせてデスクトップをプレビューする",
                        c.peek,
                        Peek,
                    ),
                    Row::switch("タスク ビュー ボタンを表示する", c.show_view, View),
                    Row::switch("タスク バーのボタンにアプリ名を表示する", c.labels, Labels),
                    Row::choice(
                        "画面上のタスク バーの位置",
                        positions
                            .into_iter()
                            .map(|(name, e)| (name.into(), Command::Edge(e), e == c.edge))
                            .collect(),
                    ),
                    bar_size(c, b.screen),
                    Row::text("バーの位置と大きさはここで変更できます。ドラッグでは変わりません。"),
                    Row::section("通知領域"),
                    Row::open(Page::Icons),
                    Row::open(Page::System),
                    Row::open(Page::Extras),
                    Row::section("マルチ ディスプレイ"),
                    Row::choice("タスク バーを表示するディスプレイ", displays),
                    Row::section("窓とバーの重なり"),
                    Row::switch(
                        "最大化した窓と重なったらバーを隠す",
                        c.hide_maximized,
                        Maximized,
                    ),
                    Row::text("最大化・フルスクリーンで隠れたときは、画面の端では開きません。"),
                    Row::text("Ctrl ＋ Esc または ⌘ 単押しでスタートを開けます。"),
                    Row::switch("バーに重なる分割窓を縮める", c.fit_tiled, FitTiled)
                        .disabled(!b.ax && !c.fit_tiled),
                    Row::text("左右半分や四分割の窓を、バーに重なる分だけ小さくします。"),
                    Row::switch("手前の最大化した窓を縮める", c.fit_windows, Fit)
                        .disabled(!b.ax && !c.fit_windows),
                    Row::text("自動非表示がオンのときは、窓の大きさを変えません。"),
                ];
                if !b.ax {
                    rows.push(Row::link(
                        &format!("{}を開く（窓の調整は未許可）", b.setup.os.access_name()),
                        Hit::Access,
                    ));
                }
                rows.extend([
                    Row::section("関連設定"),
                    Row::open(Page::Preview),
                    Row::open(Page::Keys),
                    Row::link("図で見る操作ガイド", Hit::Help),
                ]);
                rows
            }
            Page::Colors => vec![
                Row::switch("タスク バーとスタートにライト テーマを使う", c.light, Light),
                Row::switch("透明効果", c.transparent, Transparent),
                Row::text("Mac で「透明度を下げる」を有効にすると透明効果は抑えられます。"),
                Row::section("関連設定"),
                Row::open(Page::Taskbar),
                Row::link("Mac のシステム設定を開く", Hit::Url(menu::SYSTEM_URL)),
            ],
            Page::Start => vec![
                Row::link("スタートのタイルを編集する", Hit::EditTiles),
                Row::text("見出しを押すとグループ名を変更できます。"),
                Row::switch("最近追加されたアプリを表示する", c.show_added, Added),
                search(),
                Row::text("縦配置、複数段、小さいボタンのときは検索アイコンになります。"),
                Row::section("関連設定"),
                Row::open(Page::Keys),
                Row::open(Page::Taskbar),
                Row::link("スタートの操作ガイド", Hit::Help),
            ],
            Page::Preview => vec![
                Row::switch(
                    "開いているウィンドウのプレビューを表示する",
                    c.previews,
                    Previews,
                ),
                Row::switch(
                    "サムネイルに合わせて窓を拡大表示する",
                    c.window_peek,
                    WindowPeek,
                )
                .disabled(!c.previews),
                Row::choice(
                    "プレビューが表示されるまでの時間",
                    [(150, "すぐに"), (380, "標準"), (800, "ゆっくり")]
                        .into_iter()
                        .map(|(n, s)| {
                            (
                                format!("{s}　{n} ミリ秒"),
                                Command::Delay(n),
                                c.delay_ms == n,
                            )
                        })
                        .collect(),
                ),
                Row::switch(
                    "タスク バーの端でデスクトップをプレビューする",
                    c.peek,
                    Peek,
                ),
                Row::section("ウィンドウの操作"),
                Row::link(
                    &format!("画面収録を開く　{}", status(b.capture)),
                    Hit::Capture,
                ),
                Row::link(
                    &format!("{}を開く　{}", b.setup.os.access_name(), b.access_status()),
                    Hit::Access,
                ),
                Row::text("画像が一度取れなくても、前の画像を表示してもう一度試します。"),
                Row::text("プレビューを閉じると、画像は消えます。"),
            ],
            Page::Keys => {
                let mut rows = vec![
                    Row::choice(
                        "⌘ を単独で押して離すとスタートを開く",
                        [
                            ("左右の ⌘", WinKey::Both),
                            ("左 ⌘", WinKey::Left),
                            ("右 ⌘", WinKey::Right),
                            ("単押しを使わない", WinKey::Off),
                        ]
                        .into_iter()
                        .map(|(name, k)| (name.into(), Command::Win(k), k == c.win_key))
                        .collect(),
                    ),
                    Row::link(
                        if c.win_key == WinKey::Off {
                            "入力監視　不要（⌘ 単押しはオフ）"
                        } else if b.have_keys && !b.setup.input {
                            "入力監視　不要（⌘ 単押しは有効）"
                        } else if b.have_keys {
                            "入力監視　許可済み"
                        } else {
                            "単押しのために入力監視を開く"
                        },
                        Hit::Input,
                    )
                    .disabled(c.win_key == WinKey::Off),
                    Row::text(if b.failed_keys.contains(&None) {
                        "Ctrl ＋ Esc を登録できませんでした。左端のボタンからスタートを開いてください。"
                    } else {
                        "Ctrl ＋ Esc でもスタートを開閉できます。"
                    }),
                    Row::section("ショートカット"),
                    Row::text("選んだキーが Mac の操作より優先される場合があります。"),
                ];
                rows.extend(Shortcut::ALL.into_iter().map(|s| {
                    let label = if b.failed_keys.contains(&Some(s)) {
                        format!("競合あり　{}", s.label())
                    } else {
                        s.label().into()
                    };
                    Row::new(
                        label,
                        Kind::Switch(c.shortcuts.contains(&s), Operation::Run(Command::Chord(s))),
                    )
                }));
                rows
            }
            Page::Setup => self.setup_rows(b),
            Page::Access => vec![
                Row::new("はじめの設定を開く", Kind::Link(Operation::Go(Page::Setup)))
                    .hint("初期設定 権限 許可 Dock setup"),
                Row::text("未許可の項目を押すと、設定の手順を確認できます。"),
                Row::link(
                    &format!("{}　{}", b.setup.os.access_name(), b.access_status()),
                    Hit::Access,
                ),
                Row::text(
                    "窓の切り替え・サイズ調整・最小化・閉じる操作やメニューバーの連携に使います。",
                ),
                Row::link(&format!("画面収録　{}", status(b.capture)), Hit::Capture),
                Row::text("プレビュー画像の表示に使います。画像は保存しません。"),
                Row::link(
                    &format!(
                        "入力監視　{}",
                        if b.have_keys && !b.setup.input {
                            "不要（⌘ 単押しは有効）"
                        } else if c.win_key == WinKey::Off && !b.setup.input {
                            "不要（⌘ 単押しはオフ）"
                        } else {
                            status(b.setup.input)
                        }
                    ),
                    Hit::Input,
                )
                .disabled(c.win_key == WinKey::Off && !b.setup.input),
                Row::text("⌘ の単押しに使います。押した文字は保存しません。"),
                Row::section("起動"),
                Row::new(
                    if b.login == 2 {
                        "ログイン時に起動する（承認待ち）"
                    } else {
                        "ログイン時に起動する"
                    },
                    Kind::Switch(b.login == 1, Operation::Run(Command::Action(Hit::Login))),
                ),
                Row::section(format!("TenBar  {}", env!("CARGO_PKG_VERSION"))),
                Row::link("図で見る操作ガイド", Hit::Help),
                Row::link("Mac のシステム設定を開く", Hit::Url(menu::SYSTEM_URL)),
            ],
            Page::Area => vec![
                Row::open(Page::Icons),
                Row::open(Page::System),
                Row::open(Page::Extras),
                Row::section("時計"),
                Row::switch("タスク バーの時計に秒を表示する", c.seconds, Seconds),
                Row::section("関連設定"),
                Row::link("通知の設定を開く", Hit::Url(menu::NOTIFY_URL)),
                Row::link("サウンドの設定を開く", Hit::Url(menu::SOUND_URL)),
                Row::link("ネットワークの設定を開く", Hit::Url(menu::NET_URL)),
                Row::link("キーボードの設定を開く", Hit::Url(menu::KEYBOARD_URL)),
            ],
            Page::Icons | Page::System => self.indicators(b, page),
            Page::Extras => self.extra_rows(b),
        }
    }
}

impl Preferences {
    fn indicators(&self, b: &Bar, page: Page) -> Vec<Row> {
        let c = &b.config;
        let system = page == Page::System;
        let mut rows = if system {
            vec![Row::text(
                "オフにしたアイコンは、タスク バーにも「∧」の中にも表示されません。",
            )]
        } else {
            vec![
                Row::new(
                    "常にすべてのアイコンを通知領域に表示する",
                    Kind::Switch(c.tray_all, Operation::All),
                ),
                Row::text(
                    "オンで時計の横、オフで「∧」の中に表示します。空きがない場合は「∧」に入ります。",
                ),
            ]
        };
        let mut entries = c.tray.iter().enumerate().collect::<Vec<_>>();
        if system {
            entries.retain(|(_, e)| e.source.app_path().is_none());
            entries.sort_by_key(|(_, e)| match e.source {
                Source::Clock => 0,
                Source::Sound => 1,
                Source::Network => 2,
                Source::Power => 3,
                Source::Language => 4,
                Source::Control => 5,
                Source::Actions => 6,
                Source::TenBar => 7,
                _ => 8,
            });
        }
        for (i, entry) in entries {
            if system && entry.source == Source::TenBar {
                rows.push(Row::section("ショートカット"));
            }
            let show = c.tray_all || entry.visible;
            let placed = b.cells.iter().any(|(k, _)| *k == entry.source.item(i));
            let indicator = Kind::Indicator {
                icon: entry.source.clone(),
                on: if system {
                    entry.enabled
                } else {
                    entry.enabled && show
                },
                op: if system {
                    Operation::Enabled(i)
                } else {
                    Operation::Visible(i)
                },
                index: (!system).then_some(i),
            };
            let title = if entry.source == Source::Power {
                entry.source.label()
            } else {
                b.indicator_name(&entry.source)
            };
            let mut row = Row::new(title, indicator);
            if !system {
                row = row
                    .disabled(!entry.enabled || c.tray_all)
                    .hint(if !entry.enabled {
                        "システム アイコンがオフです"
                    } else if show && !placed {
                        "空きがないため「∧」に表示"
                    } else if matches!(entry.source, Source::App(_)) {
                        "アプリのショートカット"
                    } else if entry.source.temporary() && entry.source.binding() == 0 {
                        "再選択が必要です"
                    } else if matches!(entry.source, Source::Extra { .. }) {
                        "Mac のメニューバー"
                    } else if !show {
                        "隠れているインジケーター"
                    } else {
                        "タスク バーに表示"
                    });
            }
            if !system && entry.enabled && placed {
                match entry.source {
                    Source::Power => row.hint = b.indicator_name(&entry.source),
                    Source::Network => row.hint = b.network.description().into(),
                    Source::Language if !b.input.name.is_empty() => row.hint = b.input.name.clone(),
                    Source::Sound => {
                        if let Some((value, muted)) = b.sound {
                            row.hint = if muted {
                                "ミュート".into()
                            } else {
                                format!("音量　{}%", (value * 100.).round())
                            };
                        }
                    }
                    _ => (),
                }
            }
            rows.push(row);
        }
        if !system {
            rows.push(Row::open(Page::Extras));
            rows.push(Row::open(Page::System));
            rows.push(Row::text(
                "アプリを通知領域へドラッグして、ショートカットを追加することもできます。",
            ));
        } else {
            rows.push(Row::open(Page::Icons));
        }
        rows
    }
    fn extra_rows(&self, b: &Bar) -> Vec<Row> {
        let mut rows = vec![
            Row::text("上部のメニューバーにある対応項目を TenBar から呼び出せます。"),
            Row::text(
                "追加するとアプリのアイコンを表示します。元のアイコンとメニューは上部に残ります。",
            ),
        ];
        if !b.ax {
            rows.push(Row::link(
                &format!("Mac の{}を開く", b.setup.os.access_name()),
                Hit::Access,
            ));
            rows.push(Row::text(
                "許可した後に、この画面で「項目を調べる」を押してください。",
            ));
        } else {
            if b.config
                .tray
                .iter()
                .any(|e| e.source.temporary() && e.source.binding() == 0)
            {
                rows.push(Row::text(
                    "再起動したため、一部の項目を「項目を調べる」から選び直してください。",
                ));
            }
            rows.push(
                Row::new(
                    if self.scan_result.is_some() {
                        "項目を調べています…"
                    } else {
                        "項目を調べる"
                    },
                    Kind::Link(Operation::Refresh),
                )
                .disabled(self.scan_result.is_some()),
            );
            if !self.note.is_empty() {
                rows.push(Row::text(&self.note));
            }
            for src in &self.extras {
                let saved = b.config.tray.iter().find(|e| e.source.same(src));
                let on = saved.is_some_and(|e| e.source.current(src));
                let row = Row::new(
                    src.label(),
                    Kind::Indicator {
                        icon: src.clone(),
                        on,
                        op: Operation::Insert(src.clone()),
                        index: None,
                    },
                );
                rows.push(row.hint(if on {
                    "追加済み"
                } else if saved.is_some() {
                    "オンで再選択"
                } else if src.temporary() {
                    "再起動後に再選択が必要"
                } else {
                    "オンで追加"
                }));
            }
        }
        rows.push(Row::section("アプリを開くだけのとき"));
        rows.push(Row::text(
            "バーのアプリを右クリックして「通知領域に追加」を選べます。許可は不要です。",
        ));
        rows.push(Row::section("関連設定"));
        rows.push(Row::open(Page::Icons));
        rows
    }
}
