# TenBar の通知領域を Windows 10 に近づける

**調査対象**　TenBar 0.2.0（`f82749e`）と日本語版 Windows 10。現状はリポジトリのコードと同梱図で確認した。macOS 26.2 SDK、Apple の公開 API、他のメニューバー管理アプリのソースを照合した。外部アプリやこの Mac のメニューバーには接続していない。以下の「案」とテスト表は未実装・未検証。

**優先したい体験**　Mac 右上の常駐アプリを TenBar の ∧ に追加する。よく使うアイコンだけ時計の横に引き出す。クリックすると、そのアプリの操作に届く。上部メニューバーの元の項目はそのまま残す。

## 1　いま見えるもの、目指す動き

| TenBar の右端 | ∧ を開くと |
|---|---|
| ![現在のバー右端。山形、通信、音量、入力、時計、吹き出し](before/right.png) | ![現在のトレイ。設定への固定ボタンが6個](before/tray.png) |

**配置案**　下の A・B・C は利用者が追加した常駐アプリの例。実際の Mac から採取した項目ではない。

```text
 Mac 上部         アプリ   ファイル   編集              A   B   C   Wi-Fi   電池
                 └── 操作中のアプリごとに変化 ──┘         │   │   │
                                              対応する項目を追加
                                                         ↓   ↓   ↓
 TenBar の ∧ を開く                                   ┌─────┬─────┐
                                                      │  B  │  C  │
                                                      └─────┴─────┘
                                                   押したまま ↕ 移動
 TenBar の右端       …   アプリボタン              │ ∧ │  A  │ 電池 │ 通信 │ 音量 │ あ │ 時計 │ 通知 │
```

- **∧ と時計の横を往復**　B を時計の横へドラッグすると、次から A、B が並ぶ。B を ∧ に戻すと C と一緒に収納される。ドラッグできない場合は右クリックから同じ場所を選べる。
- **クリック**　TenBar 自身の音量・入力などはその場で開く。外部アプリの対応項目では、右上に元のメニューが開くことがある。元の項目を操作できないときは、その理由と代替手段を示す。
- **初回の入口**　空白を右クリック →「通知領域」→「Mac のメニューバーから追加」。収納が空で ∧ を隠しても追加手段が残る。元のバーのアイコンを画面下まで直接ドラッグできることは想定しない。

### Windows 10 の基準

| 観点 | 実際の Windows 10 で確認できること | TenBar での扱い |
|---|---|---|
| ∧ の内容 | 常駐アプリの小さなアイコンが、個数に応じて格子状に並ぶ。[日本語版の画面例](https://hamachan.info/win10/win/tuti.html) | 見出しと常時表示の項目名を外し、必要時に名前や状態を表示。現在の設定リンクは吹き出しに集約 |
| 配置 | 表示中と隠し領域の間を双方向にドラッグできる。アプリごとの表示とシステムアイコンのオン・オフは別の設定。[Microsoft の Windows 10 欄](https://support.microsoft.com/ja-jp/windows/experience/personalization/customize-the-taskbar-in-windows) | 収納、常時表示、TenBar から外す、の3通り。取り外しても Mac 側の表示やアプリ実行は維持 |
| 一括表示 | 「常にすべてのアイコンを通知領域に表示する」がある。[NEC の Windows 10 設定例](https://faq.nec-lavie.jp/fa/qa/web/knowledge19172.html) | 一括表示を解除したときに個別の並びを復元。幅不足のときは一時的に ∧ に退避 |
| ホバー・左・右 | ヒントや状態を表示できる。左クリックの結果はアプリ次第、右クリックは通常コンテキストメニュー。[Microsoft の通知領域仕様](https://learn.microsoft.com/en-us/windows/win32/shell/notification-area) | その項目で確認できる操作のみ提供。単なるアプリ起動には「アプリを開く」と明示 |
| キーボード | Win＋B は通知領域の先頭にフォーカス。[Microsoft のキー仕様](https://support.microsoft.com/ja-jp/accessibility/windows/keyboard-shortcuts-in-windows) | 既存の任意の ⌘＋B から ∧ を展開後も矢印・Enter・Esc で操作できるようにする。⌘ 単押し設定とは独立 |

**大きさの参考**　[Windows 10 の展開例](https://hamachan.info/WordPress2019/wp-content/uploads/2017/01/tuuti20h2-8.png) は7件で約120×120 px。∧ を中心に3列、約40 px 間隔で約16 px の絵柄、バー内の隣接アイコン中心は約24 px 間隔。出典では20H2の画像を使い、22H2でも同じ操作と説明している。これは1枚の観察値であり、表示倍率・テーマ・件数で変わる。Mac ではまず 40 pt のマス、16 pt の絵柄で比較し、Retina では同じ論理サイズを保つ。

## 2　コードから分かった差

| 現在の実装 | 体験上の差 | 参照箇所 |
|---|---|---|
| ∧ のヒントは「隠れているインジケーターを表示します」。実体は 272×202 pt に 80×70 pt の固定6ボタン | Wi-Fi、Bluetooth、サウンド、通知、システム設定、タスクバーの設定が開く。常駐アプリは並ばない。Bluetooth などは吹き出し側と重複 | [ui.rs 487・818](https://github.com/yuyu1815/task_bers/blob/f82749e71d38dada7ea7c619af9e1733b92595b4/src/ui.rs#L818)、[render.rs 279–316](https://github.com/yuyu1815/task_bers/blob/f82749e71d38dada7ea7c619af9e1733b92595b4/src/render.rs#L279)、[同 749–797](https://github.com/yuyu1815/task_bers/blob/f82749e71d38dada7ea7c619af9e1733b92595b4/src/render.rs#L749) |
| ∧ は常設。右端を固定順に確保。山形は常に上向き | バーの長さが 720 pt 未満で入力、660 未満で通信、540 未満で音量、480 未満で吹き出しを省略。隠した操作は ∧ に移らない。縦置きでも上向き | [layout.rs 190–213](https://github.com/yuyu1815/task_bers/blob/f82749e71d38dada7ea7c619af9e1733b92595b4/src/layout.rs#L190)、[paint.rs 159](https://github.com/yuyu1815/task_bers/blob/f82749e71d38dada7ea7c619af9e1733b92595b4/src/paint.rs#L159)、[render.rs 75](https://github.com/yuyu1815/task_bers/blob/f82749e71d38dada7ea7c619af9e1733b92595b4/src/render.rs#L75) |
| アプリボタンが並びきらない場合の「その他のアプリ」は通常アプリのリスト | この一覧を ∧ に流用すると、メニューバー専用アプリや、1アプリが持つ複数項目が落ちる | [ui.rs 493–501](https://github.com/yuyu1815/task_bers/blob/f82749e71d38dada7ea7c619af9e1733b92595b4/src/ui.rs#L493)、[mac.rs 201–223](https://github.com/yuyu1815/task_bers/blob/f82749e71d38dada7ea7c619af9e1733b92595b4/src/mac.rs#L201) |
| `running()` は `activationPolicy == 0` のみ。窓の探索は主に `AXWindows` と通常レイヤーの窓 | Dock に出ない常駐アプリやメニューバーの小さな項目は対象外。通常の窓一覧と通知領域を別に収集する必要がある | [mac.rs 207–212](https://github.com/yuyu1815/task_bers/blob/f82749e71d38dada7ea7c619af9e1733b92595b4/src/mac.rs#L207)、[windows.rs 175–190](https://github.com/yuyu1815/task_bers/blob/f82749e71d38dada7ea7c619af9e1733b92595b4/src/windows.rs#L175)、[同 323–336](https://github.com/yuyu1815/task_bers/blob/f82749e71d38dada7ea7c619af9e1733b92595b4/src/windows.rs#L323) |
| ドラッグ対象はアプリとスタート項目。トレイ内で右クリックすると共通設定へ進む | アイコン順の入れ替え、∧ との往復、項目別の右クリックがない。アプリアイコンを右端へ落とすと通常ピンの末尾になる | [ui.rs 1475–1534](https://github.com/yuyu1815/task_bers/blob/f82749e71d38dada7ea7c619af9e1733b92595b4/src/ui.rs#L1475)、[同 1596–1621](https://github.com/yuyu1815/task_bers/blob/f82749e71d38dada7ea7c619af9e1733b92595b4/src/ui.rs#L1596)、[同 1654–1669](https://github.com/yuyu1815/task_bers/blob/f82749e71d38dada7ea7c619af9e1733b92595b4/src/ui.rs#L1654) |
| 保存対象に通常のピンとタイルがある。トレイ順・個別の表示設定はない | 追加や順序の復元ができない。通常ピンは絶対パスの `.app` だけを許すため、専用の配列が必要 | [model.rs 86–117](https://github.com/yuyu1815/task_bers/blob/f82749e71d38dada7ea7c619af9e1733b92595b4/src/model.rs#L86)、[同 170–202](https://github.com/yuyu1815/task_bers/blob/f82749e71d38dada7ea7c619af9e1733b92595b4/src/model.rs#L170)、[menu.rs 501–537](https://github.com/yuyu1815/task_bers/blob/f82749e71d38dada7ea7c619af9e1733b92595b4/src/menu.rs#L501) |
| ⌘＋B と矢印でバー内を移動できる。∧ 内の6ボタンは `results` に入らず、専用のキー処理もない | 開いた後の矢印・Enter が項目選択に届かない。Esc で閉じられる。通知領域のフォーカス位置と項目の読み上げも検査対象にする | [layout.rs 381–412](https://github.com/yuyu1815/task_bers/blob/f82749e71d38dada7ea7c619af9e1733b92595b4/src/layout.rs#L381)、[ui.rs 1125–1141](https://github.com/yuyu1815/task_bers/blob/f82749e71d38dada7ea7c619af9e1733b92595b4/src/ui.rs#L1125)、[同 1168–1244](https://github.com/yuyu1815/task_bers/blob/f82749e71d38dada7ea7c619af9e1733b92595b4/src/ui.rs#L1168) |
| 通信経路、音量、入力ソースは実値を使う。Wi-Fi ボタンは設定を開く | 通信経路から分かるのは接続種別など。信号強度・アクセスポイント一覧や接続の切り替えまでは未実装。バッテリー残量もない | [status.rs 27–101](https://github.com/yuyu1815/task_bers/blob/f82749e71d38dada7ea7c619af9e1733b92595b4/src/status.rs#L27)、[sound.rs 50–82](https://github.com/yuyu1815/task_bers/blob/f82749e71d38dada7ea7c619af9e1733b92595b4/src/sound.rs#L50)、[menu.rs 349–380](https://github.com/yuyu1815/task_bers/blob/f82749e71d38dada7ea7c619af9e1733b92595b4/src/menu.rs#L349) |

## 3　Mac 上部から何を追加できるか

[Apple のメニューバー解説](https://support.apple.com/ja-jp/guide/mac-help/-mchlp1446/mac)では、左のアプリメニュー、右の状況メニュー、コントロールセンターなどが分かれている。今回は **右側の常駐アイコン** を主な対象と解釈した。

| 対象 | 方式 | 見込み |
|---|---|---|
| 時計、入力、音量、通信状態 | 既存の自前表示を並べ替え可能にする。必要な項目だけ有効化 | **実現しやすい**　追加のアクセシビリティ・画面収録を前提にしない |
| バッテリー | [IOKit の電源情報](https://developer.apple.com/documentation/iokit/1523839-iopscopypowersourcesinfo)から、内蔵電池の有無、充電状態、残量を読む。該当電池がないときは省く | **実現しやすい**　デスクトップ Mac、UPS との区別もテスト |
| 常駐アプリの右上アイコン | アクセシビリティ機能（以下 AX）から取得できる各項目に、TenBar 側のボタンを作る | **条件付き**　項目名・対応操作を取得できるアプリから対応。アプリにより複数・ゼロのことがある |
| 変化する絵柄・同期中の印・文字だけの項目 | 状態を返す AX 属性があれば使う。実画像は任意の画面収録で試す | **条件付き**　画面外・自動非表示・カメラ切り欠き・複数画面・背景合成で欠落しうる。取得不能時はアプリ絵柄と名前に戻す |
| コントロールセンター、Spotlight など | 取得できる AX 操作だけを案内。必要な機能は TenBar 内の簡易パネルや設定への導線を用意 | **項目ごとの検証が必要**　表示元がシステムプロセスにまとまる場合がある |
| 左上の「ファイル」「編集」など | 前面アプリ固有の [AXMenuBar](https://developer.apple.com/documentation/applicationservices/kaxmenubarattribute)。前面アプリを切り替えるたびに内容も変わる | **別の機能候補**　使うなら常駐アイコンと分離する。Apple メニュー、プライバシー表示、通知本文の複製も今回の対象外 |
| 他のアプリの実物を上部から取り外す。元のメニューを常に下から出す | [NSStatusBar](https://developer.apple.com/documentation/appkit/nsstatusbar) と [NSStatusItem](https://developer.apple.com/documentation/appkit/nsstatusitem) の公開インターフェイスを確認 | **一般化の保証は困難**　他プロセスの実物を取得・移設する操作は見当たらない。元アイコンの非表示や元のメニューの位置を勝手に変えない |

### どの許可で何が変わるか

| TenBar の許可 | 固有の状態アイコン | 他社のメニューバー項目 | 実画像 |
|---|---|---|---|
| 許可なし | ○ | 本人が選んだ通常のアプリ起動リンクなら可 | 使わない |
| アクセシビリティのみ | ○ | AX で見つかり、実行できる項目だけ。アプリアイコンなどで代用 | 使わない |
| 画面収録のみ | ○ | 画像から動作や所有者を決めない。AX 操作は不可 | 提案では取り込まない |
| 両方あり | ○ | 同じ AX 操作。項目を一意に特定できたときだけ描画を強化 | 本人が追加で有効化した場合のみ試す |

- ここでの **許可なし** は、上表の2種類の許可がない状態。⌘ 単押し用の入力監視は別系統。権限がある場合も、トレイ連携を利用者が選ぶまでは他社項目を走査しない。[Apple の AX 許可確認](https://developer.apple.com/documentation/applicationservices/1460720-axisprocesstrusted)と[画面収録の許可](https://support.apple.com/ja-jp/guide/mac-help/mchld6aa7d23/27/mac/27)を分ける。
- [現在の権限説明](https://github.com/yuyu1815/task_bers/blob/f82749e71d38dada7ea7c619af9e1733b92595b4/bundle/Info.plist#L18)は主に窓操作・プレビュー用。連携を追加するときは、設定画面と権限説明にもメニューバー項目の取得・操作と任意の画像取得の用途を明記する。固定の署名・識別子・導入先を維持し、別の常駐アプリを増やさない設計を優先する。

## 4　公開 API で試す手順

### ① 項目を特定する

1. アクセシビリティ許可があるときだけ、[NSWorkspace.runningApplications](https://developer.apple.com/documentation/appkit/nsworkspace/runningapplications) から候補を取得。画面にアプリボタンを並べる既存の `running()` の絞り込みは変えない。
2. 候補ごとに `AXUIElementCreateApplication` → [AXExtrasMenuBar](https://developer.apple.com/documentation/applicationservices/kaxextrasmenubarattribute) → [AXChildren](https://developer.apple.com/documentation/applicationservices/kaxchildrenattribute)。[メニューバー項目のロール](https://developer.apple.com/documentation/applicationservices/kaxmenubaritemrole)、有効状態、[識別子](https://developer.apple.com/documentation/applicationservices/kaxidentifierattribute)、名前と対応操作を調べる。対応しない属性を欠損として扱う。
3. 永続的な保存候補は **アプリのバンドル ID ＋ そのアプリ内で一意の項目 ID**。同じアプリに複数あれば別々に登録。値の安定性はアプリ別に再起動後も確認する。重複時に PID、表示座標、左からの順、変化する曲名や通信量を頼りに誤操作しない。確定できないときは「再選択」とする。
4. 保存するのは利用者が選んだ項目と表示順・表示先。未起動のアプリは設定上の位置だけ残す。実行中の PID・AX オブジェクト・画像・メニュー全文は永続化しない。旧設定のピンやタイルと別管理にする。

### ② 左右クリックと表示位置

| 場面 | 提案する処理 |
|---|---|
| 左クリック、Enter | 操作直前にアプリ・項目・有効状態を再検証。[対応アクション一覧](https://developer.apple.com/documentation/applicationservices/1462053-axuielementcopyactionnames)に [AXPress](https://developer.apple.com/documentation/applicationservices/kaxpressaction) があれば一度だけ送る。押下が即実行になるアプリもあるので、追加時に勝手に試さない |
| 右クリック、キーボードのメニュー操作 | [AXShowMenu](https://developer.apple.com/documentation/applicationservices/kaxshowmenuaction) をサポートする項目では「元のメニューを開く」を提供。物理的な右クリックと同じ結果は保証できない。TenBar 側の並べ替え・収納・取り外しにも必ず到達できるようにする |
| メニューが開く場所 | 自前のメニューは [NSMenu の位置指定](https://developer.apple.com/documentation/appkit/nsmenu/popup%28positioning%3Aat%3Ain%3A%29?changes=_8)や既存の [座標計算](https://github.com/yuyu1815/task_bers/blob/f82749e71d38dada7ea7c619af9e1733b92595b4/src/layout.rs#L147)を利用。外部の [AXUIElementPerformAction](https://developer.apple.com/documentation/applicationservices/1462091-axuielementperformaction) は要素と操作名を受け取り、表示位置を指定できない。右上に開く場合を案内する |
| 動作しない、応答が遅い | 取得失敗、無効、未対応を区別する。Apple の説明では、メニューなど処理中に応答待ちが時間切れになっても操作は成立しうる。自動で再クリックしない。対応アプリを開く手段は別ボタンとし、座標クリック・カーソル移動に切り替えない |

### ③ 正しい絵柄と軽さを両立する

- **初期版**　項目が属するアプリの絵柄、システム項目は自前の図柄を使う。表示名や状態はホバー・キーボードフォーカス時に提示。代用の絵柄から同期済みや接続中と断定しない。
- **実画像を使う試作**　[現行の窓キャプチャ](https://github.com/yuyu1815/task_bers/blob/f82749e71d38dada7ea7c619af9e1733b92595b4/src/windows.rs#L259)は単独ウィンドウ用。SDK 26.2 の `SCStream.h` 122–124 行では [includeMenuBar](https://developer.apple.com/documentation/screencapturekit/sccontentfilter/includemenubar) は macOS 14.2 以降、単独ウィンドウのフィルタには無効。[TenBar の対応下限は14.0](https://github.com/yuyu1815/task_bers/blob/f82749e71d38dada7ea7c619af9e1733b92595b4/bundle/Info.plist#L15)。14.0・14.1は代替アイコンを基本とする。14.2 以降も画面用フィルタで [sourceRect](https://developer.apple.com/documentation/screencapturekit/scstreamconfiguration/sourcerect) を当該項目の範囲に絞り、[ScreenCaptureKit](https://developer.apple.com/documentation/screencapturekit/capturing-screen-content-in-macos) で単発取得を検証する。
- **表示範囲**　複数画面では AX の位置から対象ディスプレイとローカル座標へ変換し、出力ピクセル数を倍率に合わせる。非表示、絵柄の重なり、取得前後での位置変更、バックグラウンド色が不自然な場合は代用に戻す。表示対象を確定できないときは撮らない。ディスク・ログ・通信には残さない。
- **負荷**　[既存の約450 ms 更新](https://github.com/yuyu1815/task_bers/blob/f82749e71d38dada7ea7c619af9e1733b92595b4/src/ui.rs#L983)に全アプリの AX 呼び出しを足さない。初回の追加画面、トレイ展開、起動・終了、画面変更などのタイミングで必要分だけ取得する。[AXObserver](https://developer.apple.com/documentation/applicationservices/1462089-axobserveraddnotification) は通知未対応があり得るため、必要なら展開時に再照合。AX 通信は描画経路から外し、[時間制限](https://developer.apple.com/documentation/applicationservices/axuielement_h)と連続失敗時の待ち時間を設ける。画面収録や AX を取り消した場合は保留結果を捨て、参照と画像を解放する。

### 実装先例から分かる限界

[Ice](https://github.com/jordanbaird/Ice#readme) に、隠した項目を別のバーで開く機能とドラッグで整理する UI がある。これを操作の先例とする。

[IceMelt の Tahoe 向け調査](https://github.com/pnikolaidis/icemelt-26#readme)は macOS 26 で項目ウィンドウの所有プロセスがコントロールセンターに集約される事例を報告している。[AX で子要素を取得する処理](https://github.com/pnikolaidis/icemelt-26/blob/017cc394ff2d1ee9c62c1041de1107c87b793a3c/MenuBarItemService/SourcePIDCache.swift#L141-L162)と[アプリの絵柄で代用する処理](https://github.com/pnikolaidis/icemelt-26/blob/017cc394ff2d1ee9c62c1041de1107c87b793a3c/IceMelt/MenuBar/MenuBarItems/MenuBarItemImageCache.swift#L258-L269)が参考になる。一方、[ウィンドウとの対応付け](https://github.com/pnikolaidis/icemelt-26/blob/017cc394ff2d1ee9c62c1041de1107c87b793a3c/MenuBarItemService/SourcePIDCache.swift#L204-L216)には非公開関数や位置からの推定も含まれる。TenBar ではその部分に依存せず、関連付けに確信が持てる AX 要素だけを操作する。これらの事例は Apple による将来の動作保証ではない。

## 5　実装するなら、この順で確かめる

| 段階 | 使えるようにすること | 受け入れ条件 |
|---|---|---|
| 先行検証 | 試験用の常駐アプリで、表示中の2項目を別々に検出し、選んだ一つを呼び出す | 画面収録なし。独立した2項目を取り違えない。Mac 上部にある実物の位置は変わらない |
| 初回の完成範囲 | 右端・∧ の双方向ドラッグ、順序保存、項目別の表示、キーボード、バッテリー、対応する常駐項目の追加 | 画面が狭くても優先度の低い項目を ∧ から呼べる。外部項目に対応できないときは理由を示す。現行の6個の設定へも別経路が残る |
| 精度向上 | 実画像の任意表示、対応する状態更新、元のメニューの呼び出し、必要なシステム項目の自前パネル | 元メニューが上側に出る項目を明示。画像取得の失敗で操作可能な項目を消さない。負荷と画像保持期間を実測する |

**未実施の検証表**　この順で試すと、OS ごとの差と TenBar 自体の不具合を分けられる。

| 試す場面 | 確認すること |
|---|---|
| 0・1・2・7・20件 | 空なら ∧ を省略し追加手段を確保。7件で余白が過大にならない。多数でも末尾へ到達できる |
| 並べ替え → 再起動 → 常駐アプリを逆順に起動 | ピン、タイル、トレイ位置が独立して復元。アプリが起動していない間も希望位置は保持 |
| 同一アプリに複数の項目、名前が変化、項目 ID なし | 項目ごとに識別。確定不能なら操作せず再選択。別のアプリを起動しない |
| 左・右クリック、右クリック非対応、長いメニューの表示中 | 対応操作が一度だけ実行される。処理中にバーが固まらず、二重送信がない |
| ⌘＋B → ∧ → Enter → 矢印 → Esc | キーを有効にした場合に外枠から内部へ進める。Esc で元の位置へ戻る。読み上げ用の名前も確認 |
| 未許可 → AX のみ → 画面収録も許可 → 取り消し | 各段階で上の権限表に一致。許可なしでも固有の項目を使え、取り消し時は画像が残らない |
| 上下左右、狭い画面、2段、Retina と外部画面、切り欠き、フルスクリーン | パネルは画面内。隠れた元の項目を誤認しない。画面切り替え後に隣のアイコンが写らない |
| macOS 14.0・14.2・15・26系、外部アプリの応答停止、スリープ復帰 | 対応表を OS 別に記録。待機時の画面取得は0回。操作前後の CPU、メモリ、展開時間、AX 呼び出し回数を比較 |

### 調査の境界

この調査で確認したのは **Windows 10 の表示例・公開仕様、TenBar の現コード、実装の先例**。この Mac のメニューバーにどの項目があるか、各社のアプリがどの操作に応答するか、元のポップアップがどこに開くかは、利用者の許可と対象を絞った実機検証が必要になる。
