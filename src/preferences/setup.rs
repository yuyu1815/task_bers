//! The checklist is a detail page in the normal Settings panel. Reserve a
//! stable row for each conditional item, even while its height is zero.
use super::*;
use crate::{
    dock::Feedback,
    update::{Status, location::Problem},
};
use std::time::Instant;
use tenbar::setup::{ACCESS, CAPTURE, Facts, INPUT, Mac, Permission, STEPS};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Action {
    Permission(Permission),
    Later,
    Applications,
    Quit,
    Reveal,
    Move,
    Undo,
    DockSettings,
    Login,
    LoginSettings,
    Restart,
}

#[derive(Clone, PartialEq, Eq)]
pub(super) struct StepRow {
    pub id: Step,
    pub status: String,
    pub done: bool,
    pub expanded: bool,
    pub actions: Vec<(String, Action)>,
    pub diagram: Option<(tenbar::setup::Side, tenbar::setup::Side)>,
}
impl StepRow {
    fn button(&mut self, label: impl Into<String>, action: Action) {
        self.actions.push((label.into(), action));
    }
}

impl Bar {
    pub(super) fn access_status(&self) -> &'static str {
        if !self.ax {
            "未許可"
        } else if self.setup.os == Mac::SelectedApps {
            "許可済み（選んだアプリだけの場合があります）"
        } else {
            "許可済み"
        }
    }
    pub(crate) fn setup_open(&self) -> bool {
        self.preferences
            .as_ref()
            .is_some_and(|p| p.shown && p.page == Page::Setup)
    }
    pub(super) fn finish_setup(&mut self, closed: bool) {
        let facts = self.setup_facts();
        facts.close(&mut self.config.setup);
        self.persist();
        if closed
            && !self.demo
            && !self.store.dirty
            && (facts.recommended_missing() || facts.location)
        {
            self.message("続きは「設定 → アクセス許可」から開けます。");
        }
    }
    pub(crate) fn update_setup(&mut self, before: Facts) {
        let Some(mut p) = self.preferences.take() else {
            return;
        };
        let now = self.setup_facts();
        if !self.demo
            && let Some(Step::Permission(permission)) = p.checklist.selected
            && matches!(permission, Permission::Capture | Permission::Input)
            && !self.granted(permission)
            && mac::settings_active()
        {
            self.setup
                .requests
                .observed_settings(permission, Instant::now());
        }
        let mut granted = vec![];
        if !before.ax && now.ax {
            granted.push(self.setup.os.access_name());
        }
        if !before.capture && now.capture {
            granted.push("画面収録");
        }
        if !before.have_keys && now.have_keys && p.checklist.selected == Some(INPUT) && !now.ax {
            granted.push("入力監視");
        }
        let completed = match p.checklist.selected {
            Some(ACCESS) => !before.ax && now.ax,
            Some(CAPTURE) => !before.capture && now.capture,
            Some(INPUT) => !now.needs_input(&self.config.setup),
            Some(Step::Login) => !before.login && now.login,
            Some(Step::Copies) => !now.copies,
            Some(Step::Dock) => {
                self.setup.feedback != Feedback::Moving
                    && !now.overlap
                    && self.setup.dock.side.restore(&self.config.setup).is_none()
            }
            _ => false,
        };
        if completed {
            p.checklist.advance(now, &self.config.setup);
            p.focus_setup(self);
        } else {
            p.refresh(self);
        }
        if !self.demo && !granted.is_empty() {
            p.panel.show(false);
            p.panel
                .announce(&format!("{}を許可しました", granted.join("、")));
        }
        self.preferences = Some(p);
    }
}

fn optional_text(text: Option<String>) -> Row {
    text.map(Row::text)
        .unwrap_or_else(|| Row::new("", Kind::Hidden))
}

impl Preferences {
    pub(super) fn begin_setup(&mut self, b: &mut Bar, mode: Open) {
        b.prepare_setup();
        self.previous.clear();
        self.upgrade = mode == Open::Upgrade;
        self.checklist = Checklist::begin(b.setup_facts(), &mut b.config.setup, mode);
        b.persist();
        self.visit(b, Page::Setup, false);
        self.focus_setup(b);
    }

    fn primary(&self) -> Target {
        self.rows
            .iter()
            .enumerate()
            .find_map(|(i, row)| {
                if let Kind::Step(step) = &row.kind
                    && step.expanded
                {
                    Some(if step.actions.is_empty() {
                        Target::Item(i)
                    } else {
                        Target::Action(i, 0)
                    })
                } else {
                    None
                }
            })
            .unwrap_or(Target::Finish)
    }

    pub(super) fn focus_setup(&mut self, b: &Bar) {
        self.rows = self.content(b);
        let primary = self.primary();
        self.focus = Some(primary);
        self.hot = None;
        self.down = None;
        self.ensure_focus(b, primary);
        self.draw(b);
    }

    // The restart button can appear between mouse-down and mouse-up, or
    // while "Later" has keyboard focus. Never substitute the new action.
    pub(super) fn remap_setup_actions(&mut self, rows: &[Row]) {
        for (i, (old, new)) in self.rows.iter().zip(rows).enumerate() {
            let (Kind::Step(old), Kind::Step(new)) = (&old.kind, &new.kind) else {
                if matches!(old.kind, Kind::Hidden) != matches!(new.kind, Kind::Hidden) {
                    self.down = None;
                    self.hot = None;
                }
                continue;
            };
            if old != new {
                self.down = None;
                self.hot = None;
                if self.focus == Some(Target::Item(i))
                    && old.expanded
                    && old.actions.is_empty()
                    && !new.actions.is_empty()
                {
                    self.focus = Some(Target::Action(i, 0));
                } else if let Some(Target::Action(row, j)) = self.focus
                    && row == i
                    && let Some((_, op)) = old.actions.get(j)
                {
                    self.focus = Some(
                        match new.actions.iter().position(|(_, action)| action == op) {
                            Some(k) => Target::Action(i, k),
                            None => Target::Item(i),
                        },
                    );
                }
            }
        }
    }

    pub(super) fn keep_setup_focus(&mut self, b: &Bar) {
        let Some(focus) = self.focus else { return };
        let valid = match focus {
            Target::Action(i, j) => self.rows.get(i).is_some_and(|r| {
                matches!(&r.kind,
                Kind::Step(step) if j < step.actions.len())
            }),
            Target::Item(i) => self.rows.get(i).is_some_and(Row::active),
            _ => true,
        };
        let focus = if valid { focus } else { self.primary() };
        self.focus = Some(focus);
        self.ensure_focus(b, focus);
    }

    pub(super) fn setup_action(&mut self, b: &mut Bar, i: usize, j: usize) {
        let Some(Row {
            kind: Kind::Step(step),
            disabled: false,
            ..
        }) = self.rows.get(i)
        else {
            return;
        };
        let Some(&(_, action)) = step.actions.get(j) else {
            return;
        };
        if self.page != Page::Setup || self.checklist.selected != Some(step.id) {
            return;
        }
        self.note.clear();
        match action {
            Action::Later => {
                self.checklist.skip(b.setup_facts(), &mut b.config.setup);
                b.persist();
            }
            Action::Permission(permission) => b.permission_button(permission),
            _ if b.demo => return,
            Action::Restart => b.command(Command::RelaunchSetup),
            Action::Applications => {
                if !mac::place("/Applications") {
                    b.message("Finder で「アプリケーション」を開いてください。");
                }
            }
            Action::Quit => b.quit(),
            Action::Reveal => mac::reveal_installations(),
            Action::Move | Action::Undo => b.change_dock(action == Action::Undo),
            Action::DockSettings => b.dock_settings(),
            Action::LoginSettings => mac::login_settings(),
            Action::Login => {
                if !mac::enable_login() {
                    self.note =
                        "登録できませんでした。Mac のログイン項目を確認してください。".into();
                }
                b.login = mac::login_status();
                if b.login == 1 {
                    self.checklist.advance(b.setup_facts(), &b.config.setup);
                }
            }
        }
        self.focus_setup(b);
    }

    pub(super) fn setup_rows(&self, b: &Bar) -> Vec<Row> {
        let mut rows = vec![Row::text(
            if self.upgrade && b.setup_facts().recommended_missing() {
                "まだ設定していない項目があります。"
            } else {
                "TenBar を使いやすくします。飛ばしても使えます。"
            },
        )];
        rows.extend(STEPS.map(|step| self.step_row(b, step)));
        let disabled = matches!(b.updates.status, Status::Disabled(_));
        rows.extend([
            optional_text(b.failed_keys.contains(&None).then(|| {
                "Ctrl ＋ Esc を登録できませんでした。左端のボタンからスタートを開いてください。"
                    .into()
            })),
            optional_text((!b.setup.similar.is_empty()).then(|| {
                format!(
                    "{} も動いています。バーが重なるときは、どちらかを終了してください。",
                    b.setup.similar.join("、")
                )
            })),
            Row::section("必要なときに設定するもの"),
            Row::text("アプリごとの音量と Wi-Fi の名前は、使うときに許可を求めます。"),
            Row::new(
                "自動更新",
                Kind::Switch(b.config.auto_update && !disabled, Operation::AutoUpdate),
            )
            .disabled(disabled),
            optional_text(disabled.then(|| b.updates.status.label())),
        ]);
        rows
    }

    fn step_row(&self, b: &Bar, id: Step) -> Row {
        let facts = b.setup_facts();
        let saved = &b.config.setup;
        let dock = b.setup.dock;
        let moved = dock.side.restore(saved).is_some();
        let hidden = match id {
            Step::Location => !facts.location,
            Step::Copies => !facts.copies,
            Step::Dock => !facts.overlap && !moved && b.setup.feedback != Feedback::Moving,
            INPUT => !facts.needs_input(saved),
            _ => false,
        };
        if hidden {
            return Row::new("", Kind::Hidden);
        }
        let mut step = StepRow {
            id,
            done: false,
            expanded: self.checklist.selected == Some(id),
            status: String::new(),
            actions: vec![],
            diagram: None,
        };
        let (title, hint) = match id {
            Step::Location => {
                step.status = "場所を確認".into();
                step.button("アプリケーションを開く", Action::Applications);
                step.button("TenBar を終了", Action::Quit);
                let location = if b.setup.location == Some(Problem::ReadOnly) {
                    "読み取り専用の場所"
                } else {
                    "一時的な場所"
                };
                (
                    "アプリの場所",
                    format!(
                        "TenBar が{location}から動いています。\nTenBar を終了し、「アプリケーション」フォルダに移してから開いてください。"
                    ),
                )
            }
            Step::Copies => {
                step.status = "2 か所".into();
                step.button("Finder で表示", Action::Reveal);
                step.button("あとで", Action::Later);
                ("TenBar のインストール先", "TenBar が 2 か所にあります。使わないほうをゴミ箱に入れてください。\n/Applications/TenBar.app\n~/Applications/TenBar.app".into())
            }
            Step::Permission(permission) => permission_row(b, permission, &mut step),
            Step::Dock => ("Dock の位置", dock_row(b, moved, &mut step)),
            Step::Login => {
                step.done = facts.login;
                step.status = match b.login {
                    0 => "オフ",
                    1 => "オン",
                    2 => "承認待ち",
                    _ => "見つかりません",
                }
                .into();
                let hint = if !self.note.is_empty() {
                    self.note.as_str()
                } else {
                    match b.login {
                        0 | 1 => "Mac にログインすると、TenBar も開きます。",
                        2 => "Mac の設定で TenBar をオンにしてください。",
                        _ => {
                            "TenBar が見つかりません。「アプリケーション」にあるか確認してください。"
                        }
                    }
                };
                if b.login == 0 && self.note.is_empty() {
                    step.button("オンにする", Action::Login);
                } else {
                    step.button("システム設定を開く", Action::LoginSettings);
                }
                step.button(if step.done { "次へ" } else { "あとで" }, Action::Later);
                (
                    "ログイン時に起動（任意）",
                    format!("{hint}\nシステム設定 → 一般 → ログイン項目"),
                )
            }
        };
        if !step.expanded {
            step.actions.clear();
        }
        Row::new(title, Kind::Step(step))
            .hint(hint)
            .disabled(facts.location && id != Step::Location)
    }
}

fn permission_row(b: &Bar, permission: Permission, step: &mut StepRow) -> (&'static str, String) {
    let os = b.setup.os;
    let (title, pane, purpose) = match permission {
        Permission::Access => (
            os.access_name(),
            os.access_name(),
            "窓の切り替えや最小化、⌘ キーでスタートを開く操作に使います。",
        ),
        Permission::Capture => (
            "画面収録",
            "画面収録とシステムオーディオ録音",
            "窓のプレビューに画像を表示します。画像は保存しません。",
        ),
        Permission::Input => (
            "入力監視（任意）",
            "入力監視",
            if b.failed_keys.contains(&None) {
                "⌘ キーだけでスタートを開けます。押した文字は保存しません。"
            } else {
                "⌘ キーだけでスタートを開けます。押した文字は保存しません。\n許可しなくても Ctrl ＋ Esc で開けます。"
            },
        ),
    };
    step.done = b.granted(permission);
    let skipped = match permission {
        Permission::Access => b.config.setup.skipped_accessibility,
        Permission::Capture => b.config.setup.skipped_capture,
        Permission::Input => false,
    };
    step.status = if step.done && permission == Permission::Access {
        b.access_status()
    } else if step.done {
        "許可済み"
    } else if skipped && !step.expanded {
        "あとで"
    } else {
        "未許可"
    }
    .into();
    let settings = step.done || b.setup.requests.settings(os, permission);
    let mut hint = purpose.to_owned();
    if settings {
        hint.push_str(&format!(
            "\nシステム設定 → プライバシーとセキュリティ → {pane}"
        ));
        if !step.done {
            hint.push_str(if permission == Permission::Access && os == Mac::SelectedApps {
                "\n「＋」から TenBar を追加し、「アプリを選択」で操作したいアプリを選んでください。"
            } else {
                "\nTenBar をオンにすると、この画面が自動で変わります。"
            });
        }
    }
    step.button(
        if settings {
            "システム設定を開く"
        } else {
            "続ける"
        },
        Action::Permission(permission),
    );
    if (!step.done || permission == Permission::Input && !b.have_keys)
        && b.setup.requests.suggest_restart(permission, Instant::now())
    {
        hint.push_str("\n許可したのに変わらないときは、TenBar を再起動してください。");
        step.button("再起動して完了", Action::Restart);
    }
    step.button(if step.done { "次へ" } else { "あとで" }, Action::Later);
    (title, hint)
}

fn dock_row(b: &Bar, moved: bool, step: &mut StepRow) -> String {
    let dock = b.setup.dock;
    let side = dock.side.label();
    step.status = if dock.autohide {
        format!("{side}（自動非表示）")
    } else {
        side.into()
    };
    if b.setup.feedback == Feedback::Moving {
        step.status = "確認中…".into();
        return "Dock の位置を確認しています。".into();
    }
    let path = "システム設定 → デスクトップと Dock → 画面上の位置";
    let hint = if dock.managed {
        "この Mac では、管理者が Dock の位置を決めています。"
    } else if !dock.available {
        "この Mac では、Dock の位置を自分で変更してください。"
    } else if b.setup.feedback == Feedback::Failed {
        if moved {
            step.button("元に戻す", Action::Undo);
        }
        "Dock の移動を確認できませんでした。Mac の設定で位置を確認してください。"
    } else if moved && dock.side.destination(b.config.edge).is_none() {
        step.done = true;
        step.button("次へ", Action::Later);
        step.button("元に戻す", Action::Undo);
        return format!("Dock を{side}に移しました。");
    } else if let Some(to) = dock.side.destination(b.config.edge) {
        let target = to.label();
        step.diagram = Some((dock.side, to));
        step.button(format!("Dock を{target}に移す"), Action::Move);
        if moved {
            step.button("元に戻す", Action::Undo);
        }
        step.button("自分で設定する", Action::DockSettings);
        step.button("あとで", Action::Later);
        let start = if b.setup.feedback == Feedback::Restored {
            "元に戻しました。"
        } else {
            ""
        };
        return format!(
            "{start}Dock と TenBar が、どちらも画面の{side}にあります。Dock を{target}に移すと重なりません。\n最大化した窓の大きさが変わることがあります。\n{path}"
        );
    } else {
        "Dock の位置を確認してください。"
    };
    step.button("Dock の設定を開く", Action::DockSettings);
    step.button("あとで", Action::Later);
    format!("{hint}\n{path}")
}
