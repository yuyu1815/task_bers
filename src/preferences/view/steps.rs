//! Layout, hit regions and reading order of the first-run detail page.
use super::*;
use tenbar::setup::Side;

const INDENT: f64 = 42.;
const LINE: f64 = 21.;
pub(super) struct StepLayout {
    pub(super) height: f64,
    pub(super) header: f64,
    status_width: f64,
    lines: Vec<String>,
    pub(super) buttons: Vec<Rect>,
    diagram: Option<(Side, Side, f64)>,
}

pub(super) fn clipped(rect: Rect, bottom: f64) -> Rect {
    let y = rect.y.max(TOP);
    r(
        rect.x,
        y,
        rect.w,
        ((rect.y + rect.h).min(bottom) - y).max(0.),
    )
}

impl StepLayout {
    pub(super) fn new(row: &Row, step: &setup::StepRow, width: f64, room: f64) -> Self {
        let status_width = (step.status.chars().count() as f64 * 13.5 + 12.).max(136.);
        let stack = INDENT + row.title.chars().count() as f64 * 15. + status_width + 30. > width;
        let header = if stack { 66. } else { 46. };
        let mut result = Self {
            height: header,
            header,
            status_width,
            lines: vec![],
            buttons: vec![],
            diagram: None,
        };
        if step.expanded {
            let body = width - INDENT - 16.;
            for paragraph in row.hint.lines() {
                result.lines.extend(step_lines(paragraph, body));
            }
            let mut y = header + LINE * result.lines.len() as f64 + 12.;
            let mut x = INDENT;
            for (label, _) in &step.actions {
                let w = (label
                    .chars()
                    .map(|c| if c.is_ascii() { 9. } else { 14. })
                    .sum::<f64>()
                    + 32.)
                    .max(92.);
                if x > INDENT && x + w > width - 16. {
                    x = INDENT;
                    y += 40.;
                }
                result.buttons.push(r(x, y, w, 32.));
                x += w + 8.;
            }
            result.height = y + if step.actions.is_empty() { 8. } else { 48. };
            if let Some((before, after)) = step.diagram
                && result.height + 40. <= room
            {
                let full = body >= 490. && result.height + 78. <= room;
                let extra = if full { 78. } else { 40. };
                for rect in &mut result.buttons {
                    rect.y += extra;
                }
                result.diagram = Some((before, after, if full { 62. } else { 32. }));
                result.height += extra;
            }
        }
        result
    }
}

impl Preferences {
    pub(super) fn draw_step(
        &mut self,
        s: &mut Scene,
        i: usize,
        row: &Row,
        step: &setup::StepRow,
        a: Rect,
    ) {
        let layout = StepLayout::new(row, step, a.w, self.body_bottom() - TOP);
        let header = a.at(0., 0., a.w, layout.header);
        let over = self.hot == Some(Target::Item(i));
        if step.expanded {
            s.fill(a, 0xf1f6fb);
            s.fill(a.at(0., 0., 3., a.h), BLUE);
        } else if over {
            s.fill(header, 0xeeeeee);
        }
        s.fill(a.at(0., 0., a.w, 1.), 0xd7dce0);
        let fg = if row.disabled { 0x777777 } else { INK };
        let accent = if row.disabled { 0x777777 } else { LINK };
        let bottom = self.body_bottom();
        let show_title = a.y + 12. >= TOP && a.y + layout.header - 10. <= bottom;
        if show_title {
            let mark = a.at(14., 15., 16., 16.);
            if step.done {
                s.glyph("check", mark, accent);
            } else if step.expanded {
                s.glyph("down", mark, accent);
            } else {
                s.glyph("right", mark, GRAY);
            }
            let stacked = layout.header > 46.;
            let status = if stacked {
                a.at(INDENT, 35., a.w - INDENT - 16., 22.)
            } else {
                a.at(
                    a.w - layout.status_width - 12.,
                    0.,
                    layout.status_width,
                    46.,
                )
            };
            let title = a.at(
                INDENT,
                0.,
                if stacked {
                    a.w - INDENT - 16.
                } else {
                    status.x - a.x - INDENT - 8.
                },
                46.,
            );
            if step.expanded {
                s.heading(title, &row.title, fg, 15.);
            } else {
                s.text(title, &row.title, fg, 15.);
            }
            s.text(
                status,
                &step.status,
                if step.done { accent } else { GRAY },
                13.,
            );
            let visible = clipped(header, bottom);
            if visible.h > 0. {
                if row.disabled {
                    self.reading.push(Node::text(
                        &format!("{}、{}、利用不可", row.title, step.status),
                        visible,
                    ));
                } else {
                    self.control(s, Target::Item(i), visible, true);
                }
            }
        }
        if !step.expanded {
            return;
        }
        let hint = a.at(
            INDENT,
            layout.header,
            a.w - INDENT - 16.,
            layout.lines.len() as f64 * LINE,
        );
        for (n, text) in layout.lines.iter().enumerate() {
            let line = hint.at(0., n as f64 * LINE, hint.w, LINE);
            if line.y >= TOP && line.y + LINE <= bottom {
                s.text(line, text, 0x333333, 14.);
            }
        }
        if let Some((before, after, height)) = layout.diagram {
            let area = hint.at(0., hint.h + 9., hint.w, height);
            if area.y >= TOP && area.y + area.h <= bottom {
                dock_diagram(s, area, before, after);
            }
        }
        let visible = clipped(hint, bottom);
        if visible.h > 0. {
            self.reading.push(Node::text(&row.hint, visible));
        }
        for (j, ((label, _), rect)) in step.actions.iter().zip(layout.buttons).enumerate() {
            let button = a.at(rect.x, rect.y, rect.w, rect.h);
            if button.y >= TOP && button.y + button.h <= bottom {
                self.setup_button(s, Target::Action(i, j), button, label, j == 0);
            }
        }
    }

    fn setup_button(&mut self, s: &mut Scene, t: Target, rect: Rect, label: &str, primary: bool) {
        let color = match (primary, self.down == Some(t), self.hot == Some(t)) {
            (true, true, _) => 0x004f8c,
            (true, _, true) => 0x0066b6,
            (true, _, _) => BLUE,
            (false, true, _) => 0xa8a8a8,
            (false, _, true) => 0xbebebe,
            (false, _, _) => 0xcccccc,
        };
        s.fill(rect, color);
        s.center(rect, label, if primary { WHITE } else { INK }, 14.);
        self.control(s, t, rect, true);
        if self.focus == Some(t) {
            s.border(rect.inset(2.), if primary { WHITE } else { INK }, 1.);
        }
    }

    pub(super) fn setup_footer(&mut self, s: &mut Scene, b: &Bar, h: f64) {
        let area = r(self.body_x(), h - 62., self.body_width(), 62.);
        s.fill(area.at(0., 0., area.w, 1.), 0xd7dce0);
        let help = "続きは「設定 → アクセス許可」から開けます。";
        let hint = area.at(0., 0., area.w - 116., 62.);
        s.text(hint, help, GRAY, 13.);
        self.reading.push(Node::text(help, hint));
        let facts = b.setup_facts();
        let done = !facts.location && !facts.recommended_missing();
        let label = if done { "完了" } else { "あとで" };
        self.setup_button(
            s,
            Target::Finish,
            area.at(area.w - 100., 15., 100., 32.),
            label,
            done,
        );
        self.reading.push(Node::button(
            Target::Finish,
            label,
            area.at(area.w - 100., 15., 100., 32.),
        ));
    }

    pub(super) fn setup_control(&mut self, target: Target, rect: Rect) {
        let label = match target {
            Target::Back => "アクセス許可に戻る".into(),
            Target::Minimize => "最小化".into(),
            Target::Zoom => if self.restored.is_some() {
                "元のサイズに戻す"
            } else {
                "最大化"
            }
            .into(),
            Target::Close => "設定を閉じる".into(),
            Target::Page(page) => page.info().0.into(),
            Target::Scroll => {
                self.reading
                    .push(Node::scroll(rect, self.scroll / self.max_scroll));
                return;
            }
            Target::Item(i) => {
                let row = &self.rows[i];
                match &row.kind {
                    Kind::Step(step) => format!(
                        "{}、{}、{}",
                        row.title,
                        step.status,
                        if step.expanded { "展開中" } else { "開く" }
                    ),
                    Kind::Switch(on, _) => {
                        self.reading
                            .push(Node::switch(target, &row.title, rect, *on));
                        return;
                    }
                    _ => row.title.clone(),
                }
            }
            Target::Action(i, j) => {
                let row = &self.rows[i];
                let Kind::Step(step) = &row.kind else { return };
                format!("{}、{}、{}", row.title, step.status, step.actions[j].0)
            }
            _ => return,
        };
        self.reading.push(Node::button(target, &label, rect));
    }
}

// Prefer a sentence or a whole Settings pane name on the next line. The
// normal Settings wrap is conservative enough to orphan a final "。" at 540pt.
fn step_lines(mut text: &str, width: f64) -> Vec<String> {
    let mut lines = vec![];
    while !text.is_empty() {
        let mut used = 0.;
        let mut end = text.len();
        let mut split = None;
        for (i, c) in text.char_indices() {
            let advance = match c {
                ' ' => 5.,
                _ if c.is_ascii() => 8.5,
                _ => 14.,
            };
            if used + advance > width && i > 0 {
                end = split.unwrap_or(i);
                if text[end..].starts_with(['。', '、', '」', '）'])
                    && let Some((prev, _)) = text[..end].char_indices().next_back()
                    && prev > 0
                {
                    end = prev;
                }
                break;
            }
            used += advance;
            if used > width * 0.22 && matches!(c, '。' | '、' | '→') {
                split = Some(i + c.len_utf8());
            }
        }
        lines.push(text[..end].trim().into());
        text = text[end..].trim_start();
    }
    lines
}

// Blue strip = TenBar. The small orange group moves without changing the bar.
fn dock_diagram(s: &mut Scene, area: Rect, before: Side, after: Side) {
    let small = area.h < 40.;
    let (width, thickness, gap) = if small {
        (54., 6., 234.)
    } else {
        (100., 10., 264.)
    };
    let strip = |screen: Rect, side: Side| match side {
        Side::Bottom => screen.at(0., screen.h - thickness, screen.w, thickness),
        Side::Left => screen.at(0., 0., thickness, screen.h),
        Side::Right => screen.at(screen.w - thickness, 0., thickness, screen.h),
    };
    for (x, side, title, label) in [
        (0., before, "現在", format!("どちらも{}", before.label())),
        (gap, after, "移動後", format!("Dock は{}", after.label())),
    ] {
        let screen = area.at(x, 0., width, area.h);
        s.fill(screen, WHITE);
        s.border(screen, 0x859aaf, 1.);
        s.fill(strip(screen, before), LINK);
        let dock = strip(screen, side);
        let vertical = side != Side::Bottom;
        let short = thickness + 2.;
        let long = 4. * thickness + 2.;
        let group = if vertical {
            dock.center(short, long)
        } else {
            dock.center(long, short)
        };
        s.fill(group, 0xad4b09);
        let margin = if small { 2. } else { 3. };
        let icon = short - margin * 2.;
        for i in 0..4 {
            let d = margin + i as f64 * thickness;
            s.fill(
                if vertical {
                    group.at(margin, d, icon, icon)
                } else {
                    group.at(d, margin, icon, icon)
                },
                WHITE,
            );
        }
        if small {
            s.text(
                screen.at(64., 0., 128., 32.),
                format!("{title}　{label}"),
                INK,
                13.,
            );
        } else {
            s.heading(screen.at(112., 8., 110., 22.), title, INK, 14.);
            s.text(screen.at(112., 32., 110., 22.), label, GRAY, 14.);
        }
    }
    s.glyph(
        "right",
        area.at(gap - 45., (area.h - 22.) / 2., 22., 22.),
        LINK,
    );
}
