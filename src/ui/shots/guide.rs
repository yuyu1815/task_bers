//! Quick-reference illustrations assembled exclusively from the demo
//! panels rendered in this run. Never include a user's screen or settings.
use super::*;
use objc2::{class, msg_send, rc::Allocated, runtime::AnyObject};

const BLUE: u32 = 0x006cbb;
const INK: u32 = 0x102a42;
const PAPER: u32 = 0xf1f6fb;
const GOLD: u32 = 0xffc845;

fn shot(name: &str) -> Id {
    let path = std::env::current_dir()
        .unwrap()
        .join(format!("target/shots/{name}.png"));
    unsafe {
        let raw: Allocated<AnyObject> = msg_send![class!(NSImage), alloc];
        msg_send![raw, initWithContentsOfFile:&*mac::ns(path.to_str().unwrap())]
    }
}

fn save(name: &str, s: Scene, page: Rect) {
    let mut frame = Panel::new(true);
    frame.set(page);
    frame.update(s);
    frame.snapshot(&format!("target/shots/{name}.png"));
}

fn caption(s: &mut Scene, x: f64, y: f64, number: &str, title: &str) {
    s.fill(r(x, y, 28., 28.), BLUE);
    s.center(r(x, y, 28., 28.), number, WHITE, 16.);
    s.heading(r(x + 40., y - 4., 328., 36.), title, INK, 20.);
}

fn compact_bar(s: &mut Scene, bar: &mut Bar, x: f64, y: f64, width: f64) {
    bar.screen.w = width;
    bar.config.search = tenbar::model::Search::Icon;
    bar.layout();
    s.image(r(x, y, width, 40.), bar.bar.illustration());
}

fn maximized(bar: &mut Bar) {
    let page = r(0., 0., 584., 528.);
    let mut s = Scene::default();
    s.fill(page, PAPER);
    caption(&mut s, 22., 19., "1", "最大化・フルスクリーン");
    s.fill(r(22., 62., 540., 154.), 0x113552);
    s.center(
        r(22., 70., 540., 38.),
        "画面の端にマウスを動かしても、バーは隠れたまま",
        WHITE,
        17.,
    );
    s.fill(r(53., 122., 138., 42.), WHITE);
    s.center(r(53., 122., 138., 42.), "Ctrl ＋ Esc", INK, 18.);
    s.glyph("right", r(215., 133., 20., 20.), GOLD);
    s.glyph("start", r(260., 132., 22., 22.), WHITE);
    s.text(r(295., 122., 225., 42.), "スタートを開く", WHITE, 20.);
    s.center(
        r(22., 171., 540., 39.),
        "⌘ 単押しでも開けます。Esc で閉じると、再び隠れます。",
        WHITE,
        15.,
    );
    caption(&mut s, 22., 236., "2", "左右半分・四分割");
    s.fill(r(22., 280., 540., 186.), 0x386391);
    for (a, label) in [
        (r(22., 280., 267., 186.), "左半分"),
        (r(295., 280., 267., 96.), "右上"),
        (r(295., 382., 267., 84.), "右下"),
    ] {
        s.fill(a, WHITE);
        s.fill(a.at(0., 0., a.w, 32.), 0xcce7fa);
        s.text(a.at(12., 0., a.w - 24., 32.), label, INK, 15.);
        s.center(
            a.at(0., 32., a.w, a.h - 32.),
            if a.y + a.h == 466. {
                "バーの上まで縮める"
            } else {
                "そのまま"
            },
            BLUE,
            17.,
        );
        s.border(a, BLUE, 1.);
    }
    compact_bar(&mut s, bar, 22., 466., 540.);
    save("maximized", s, page);
}

fn preview_setup() {
    let page = r(0., 0., 1200., 292.);
    let mut s = Scene::default();
    s.fill(page, PAPER);
    for (x, n, label) in [
        (24., "1", "画像が出ないとき"),
        (270., "2", "「続ける」を押して Mac で設定"),
        (757., "3", "バーのアイコンに合わせる"),
    ] {
        caption(&mut s, x, 22., n, label);
    }
    s.image(r(24., 76., 208., 154.), shot("preview"));
    s.border(r(34., 195., 188., 25.), GOLD, 2.);
    s.detail(270., 89., r(132., 193., 449., 127.), shot("setup-capture"));
    s.border(r(309., 165., 98., 38.), GOLD, 2.);
    s.image(r(757., 64., 419., 178.), shot("hover"));
    for x in [240., 727.] {
        s.glyph("right", r(x, 140., 22., 22.), BLUE);
    }
    s.text(
        r(270., 248., 684., 28.),
        "窓ごとに切り替えるときは、アクセシビリティもオンにします。",
        INK,
        14.,
    );
    save("preview-help", s, page);
}

fn setup_flow() {
    let page = r(0., 0., 1200., 390.);
    let mut s = Scene::default();
    s.fill(page, PAPER);
    caption(&mut s, 24., 22., "1", "必要な許可を一つずつ選ぶ");
    s.detail(24., 74., r(14., 98., 508., 233.), shot("setup-compact"));
    s.border(r(75., 199., 98., 38.), GOLD, 2.);
    s.glyph("right", r(535., 178., 20., 20.), BLUE);
    caption(&mut s, 564., 22., "2", "Dock と重なるときだけ移動");
    s.detail(564., 72., r(132., 239., 612., 247.), shot("setup-dock"));
    s.border(r(603., 268., 153., 38.), GOLD, 2.);
    s.fill(r(0., 336., 1200., 54.), 0x113552);
    s.center(
        r(0., 336., 1200., 54.),
        "開き直す　　Ctrl ＋ Esc　→　初期設定　→　Enter",
        WHITE,
        19.,
    );
    save("setup-flow", s, page);
}

pub(super) fn render(bar: &mut Bar) {
    preview_setup();
    setup_flow();
    bar.config = Config::default();
    maximized(bar);
    let page = r(0., 0., 1200., 1030.);
    let mut s = Scene::default();
    s.fill(page, PAPER);
    s.fill(r(0., 0., 1200., 78.), 0x113552);
    s.glyph("start", r(28., 25., 26., 26.), 0x73d4ff);
    s.heading(
        r(74., 13., 546., 52.),
        format!("TenBar  {}　操作の早見表", env!("CARGO_PKG_VERSION")),
        WHITE,
        26.,
    );
    s.heading(r(735., 15., 160., 48.), "時計の左から →", WHITE, 16.);
    s.image(r(907., 19., 265., 40.), shot("wired"));
    s.border(r(931., 19., 72., 40.), GOLD, 2.);
    s.border(r(1027., 19., 24., 40.), GOLD, 2.);
    for (x, y, i, title) in [
        (28., 100., "1", "Wi-Fi 一覧・有線 LAN"),
        (416., 100., "2", "アプリごとの音量"),
        (804., 100., "3", "歯車でコントロール センター"),
        (804., 538., "4", "電池のマークで残り時間"),
        (28., 684., "5", "最大化中はキーで呼び出す"),
        (493., 684., "6", "スタートでタイルを編集"),
        (874., 684., "7", "電源から再起動"),
    ] {
        caption(&mut s, x, y, i, title);
    }
    s.image(r(28., 143., 360., 504.), shot("network"));
    s.detail(416., 143., r(0., 86., 360., 50.), shot("mixer-start"));
    s.border(r(469., 162., 257., 29.), GOLD, 2.);
    s.glyph("down", r(584., 199., 24., 24.), BLUE);
    s.image(r(416., 229., 360., 324.), shot("sound"));
    s.text(
        r(416., 564., 360., 35.),
        "つまみをドラッグして音量を変更",
        INK,
        16.,
    );
    s.text(
        r(416., 599., 360., 35.),
        "アプリのアイコンを押すと消音",
        INK,
        16.,
    );
    s.image(r(804., 143., 368., 374.), shot("control"));
    s.detail(804., 580., r(0., 6., 360., 67.), shot("battery"));
    s.fill(r(28., 664., 1144., 1.), 0xcbdce9);
    s.detail(28., 740., r(0., 472., 419., 166.), shot("start"));
    compact_bar(&mut s, bar, 28., 906., 419.);
    s.border(r(28., 906., 48., 40.), GOLD, 2.);
    s.text(
        r(28., 961., 435., 36.),
        "Ctrl ＋ Esc または ⌘ 単押しでスタートを開く",
        INK,
        15.,
    );
    s.detail(493., 728., r(318., 0., 330., 46.), shot("start"));
    s.border(r(706., 733., 101., 38.), GOLD, 2.);
    s.detail(493., 789., r(318., 0., 330., 160.), shot("tiles"));
    s.text(
        r(493., 961., 350., 36.),
        "鉛筆で名前を変更　・　× で解除",
        INK,
        15.,
    );
    s.detail(874., 728., r(0., 417., 298., 221.), shot("power"));
    s.border(r(876., 854., 252., 40.), GOLD, 2.);
    s.text(
        r(874., 961., 298., 36.),
        "バーだけの再起動はロゴを右クリック",
        INK,
        14.,
    );
    save("quick-guide", s, page);
}
