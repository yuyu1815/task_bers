use super::*;
use crate::menu;
use tenbar::model::{Edge, Search, Shortcut, WinKey};

#[derive(Clone)]
pub(super) enum Kind {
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
    fn new(s: impl Into<String>, kind: Kind) -> Self {
        Self {
            title: s.into(),
            hint: String::new(),
            kind,
            disabled: false,
        }
    }
    fn hint(mut self, s: impl Into<String>) -> Self {
        self.hint = s.into();
        self
    }
    fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
    fn section(s: impl Into<String>) -> Self {
        Self::new(s, Kind::Section)
    }
    fn text(s: impl Into<String>) -> Self {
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
        !self.disabled && !matches!(self.kind, Kind::Section | Kind::Text)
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
                    Row::switch("タスク バーをロックする", c.locked, Lock),
                    Row::switch(
                        "デスクトップ モードでタスク バーを自動的に隠す",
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
                    Row::section("通知領域"),
                    Row::open(Page::Icons),
                    Row::open(Page::System),
                    Row::open(Page::Extras),
                    Row::section("マルチ ディスプレイ"),
                    Row::choice("タスク バーを表示するディスプレイ", displays),
                    Row::section("最大化したウィンドウ"),
                    Row::switch("窓と重なるときだけバーを隠す", c.hide_maximized, Maximized),
                    Row::text("画面の端にマウスを合わせるとバーが戻ります。"),
                    Row::switch("最大化した窓をバー内に収める", c.fit_windows, Fit)
                        .disabled(!b.ax && !c.fit_windows),
                ];
                if !b.ax {
                    rows.push(Row::link(
                        "窓の調整に必要なアクセシビリティを開く",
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
                    &format!("アクセシビリティを開く　{}", status(b.ax)),
                    Hit::Access,
                ),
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
                        if b.have_keys {
                            "入力監視を開く　単押しは有効です"
                        } else {
                            "単押しのために入力監視を開く"
                        },
                        Hit::Input,
                    ),
                    Row::text(if b.failed_keys.contains(&None) {
                        "Ctrl ＋ Esc はほかの操作と競合しています。"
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
            Page::Access => vec![
                Row::text("必要な項目をクリックすると Mac の該当する設定が開きます。"),
                Row::link(
                    &format!(
                        "入力監視　{}",
                        status(!b.demo && crate::keys::input_access())
                    ),
                    Hit::Input,
                ),
                Row::text("⌘ の単押しに使います。押した文字は保存しません。"),
                Row::link(&format!("アクセシビリティ　{}", status(b.ax)), Hit::Access),
                Row::text("窓の切り替え・最小化・閉じる操作やメニューバーの連携に使います。"),
                Row::link(&format!("画面収録　{}", status(b.capture)), Hit::Capture),
                Row::text("プレビュー画像の表示に使います。画像は保存しません。"),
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
            rows.push(Row::link("Mac のアクセシビリティを開く", Hit::Access));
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
