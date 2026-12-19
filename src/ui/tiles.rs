//! Tile editing stays in the Start panel. Use the same app list, grid
//! coordinates and first responder as normal Start navigation.
use super::{Bar, Fly, Hit};
use crate::paint::{Scene, Theme};
use tenbar::{
    launcher::{self, Focus},
    layout::{Item, Rect, r},
};

impl Bar {
    pub(super) fn edit_tiles(&mut self) {
        if self.fly != Fly::Start {
            self.dismiss();
            self.open(Fly::Start, Item::Start, true);
        }
        if launcher::groups(self.pop.frame.w) == 0 {
            self.message("タイルの表示には、スタートの横幅が 648 ポイント必要です");
            return;
        }
        self.launcher.edit_tiles = !self.launcher.edit_tiles;
        self.launcher.moving_tile = None;
        self.launcher.rail = false;
        self.hot = None;
        self.draw_popup();
    }

    pub(super) fn rename_group(&mut self, i: usize) {
        let Some((_, rect)) = self.hits.iter().find(|(hit, _)| *hit == Hit::TileTitle(i)) else {
            return;
        };
        let rect = *rect;
        self.end_editor();
        self.launcher.renaming = Some(i);
        self.launcher.moving_tile = None;
        self.hot = None;
        self.draw_popup();
        if !self.demo {
            self.pop
                .edit_title(rect.at(5., 6., 223., 24.), self.config.tile_title(i));
        }
    }

    pub(super) fn finish_title(&mut self, save: bool) {
        let Some(i) = self.launcher.renaming.take() else {
            return;
        };
        if save {
            self.config.rename_tiles(i, &self.pop.text());
        }
        self.popup_down = None;
        if !self.demo {
            self.pop.finish_editing();
            self.show_editor(true);
        }
        self.draw_popup();
        if save {
            self.persist();
        }
    }

    /// After an edit keep both the list and the tile pane scrolled to
    /// their previous positions, unless a removed row has disappeared.
    pub(crate) fn refresh_tiles(&mut self) {
        self.hot = None;
        self.launcher.moving_tile = None;
        self.launcher.drag_target = None;
        if self.fly == Fly::Start {
            let (w, h) = self.start_size();
            self.position(w, h);
            let height = launcher::tile_height(self.config.tiles.len(), launcher::groups(w));
            self.launcher.tile_offset = self
                .launcher
                .tile_offset
                .min(height.saturating_sub(launcher::tile_rows(h)));
            if matches!(self.launcher.focus, Focus::Tile(i) if i >= self.config.tiles.len()) {
                self.launcher.focus = Focus::Idle;
            }
        }
        self.regroup();
        self.draw_bar();
        self.draw_popup();
        self.persist();
    }

    pub(super) fn remove_tile(&mut self, i: usize) {
        if self.launcher.edit_tiles && i < self.config.tiles.len() {
            self.config.tiles.remove(i);
            self.refresh_tiles();
        }
    }

    pub(super) fn select_tile(&mut self, i: usize) {
        if let Some(from) = self.launcher.moving_tile.take() {
            if from != i
                && let Some(path) = self.config.tiles.get(from).cloned()
            {
                launcher::move_tile(&mut self.config.tiles, path, i);
                self.refresh_tiles();
                return;
            }
        } else {
            self.launcher.moving_tile = Some(i);
        }
        self.draw_popup();
    }

    pub(super) fn tile_key(&mut self, code: u16) -> bool {
        if self.launcher.renaming.is_some() {
            match code {
                36 | 76 | 48 => self.finish_title(true),
                53 => self.finish_title(false),
                _ => {}
            }
            return true;
        }
        match code {
            53 if self.launcher.moving_tile.is_some() => {
                self.launcher.moving_tile = None;
                self.draw_popup()
            }
            53 if self.launcher.edit_tiles => self.edit_tiles(),
            51 | 117 if self.launcher.edit_tiles => {
                if let Focus::Tile(i) = self.launcher.focus {
                    self.remove_tile(i);
                }
            }
            _ => return false,
        }
        true
    }

    pub(super) fn tile_header(
        &mut self,
        s: &mut Scene,
        t: &Theme,
        group: usize,
        b: Rect,
        top: bool,
        clipped: bool,
    ) {
        if self.launcher.renaming == Some(group) {
            s.fill(b.at(0., 3., 232., 30.), 0xffffff);
            if self.demo {
                s.text(
                    b.at(5., 0., 216., b.h),
                    self.config.tile_title(group),
                    0x101010,
                    14.,
                );
            }
            for (x, save, glyph) in [(236., true, "check"), (272., false, "close")] {
                let btn = b.at(x, 0., 36., b.h);
                if self.hit(Hit::FinishTitle(save), btn) {
                    s.fill(btn, t.hover);
                }
                s.glyph(
                    glyph,
                    btn.center(17., 17.),
                    if save { t.accent } else { t.fg },
                );
            }
            return;
        }
        let edit = self.launcher.edit_tiles;
        let end = if top && clipped { b.w - 66. } else { b.w };
        let width = if top {
            end - if edit { 58. } else { 102. }
        } else {
            end
        };
        if group * 6 < self.config.tiles.len() {
            let title = b.at(0., 0., width, b.h);
            let hot = self.hit(Hit::TileTitle(group), title);
            if hot {
                s.fill(title, t.hover);
            }
            s.text(
                title.at(0., 0., width - 30., b.h),
                self.config.tile_title(group),
                t.fg,
                13.,
            );
            if hot || edit {
                s.glyph(
                    "pencil",
                    title.at(width - 27., 0., 24., b.h).center(15., 15.),
                    t.accent,
                );
            }
        }
        if top {
            let button = b.at(width, 0., end - width, b.h);
            let hot = self.hit(Hit::EditTiles, button);
            if hot || edit {
                s.fill(button.inset(2.), if edit { t.accent } else { t.hover });
            }
            s.center(
                button,
                if edit { "完了" } else { "タイルを編集" },
                if edit { t.bg } else { t.accent },
                13.,
            );
        }
    }

    pub(super) fn edit_tile_scene(&mut self, s: &mut Scene, t: &Theme, b: Rect, i: usize) {
        if self.launcher.moving_tile == Some(i) {
            s.border(b, t.accent, 3.);
            s.glyph("check", b.at(8., 8., 15., 15.), t.accent);
        }
        let close = b.at(b.w - 28., 0., 28., 28.);
        if self.hit(Hit::RemoveTile(i), close) {
            s.fill(close, 0xc42b1c);
            s.glyph("close", close.center(14., 14.), 0xffffff);
        } else {
            s.glyph("close", close.center(14., 14.), t.fg);
        }
    }

    pub(super) fn tile_hint(&self, s: &mut Scene, t: &Theme, y: f64, h: f64) {
        if y + 46. <= h && (self.launcher.edit_tiles || self.config.tiles.is_empty()) {
            let label = if self.config.tiles.is_empty() && !self.launcher.edit_tiles {
                "「タイルを編集」でアプリを追加できます"
            } else if self.launcher.moving_tile.is_some() {
                "移動先のタイルを選択　・　Esc で取消"
            } else {
                "左の一覧で追加　・　ドラッグで移動　・　× で解除"
            };
            s.text(r(launcher::GRID, y + 5., 308., 32.), label, t.hint, 12.);
        }
    }
}
