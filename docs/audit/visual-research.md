# TenBar と日本語版 Windows 10 を見比べる

2026年12月14日調査。対象は [TenBar v0.2.0（f82749e）](https://github.com/yuyu1815/task_bers/tree/f82749e71d38dada7ea7c619af9e1733b92595b4) と、デスクトップモードの Windows 10 22H2。後から入った変更の評価は含まない。TenBar 側は同梱図と同じ版の Rust コードを調べた。個人の画面、通知、メニュー、ファイルを採取していない。図が更新された場合は[比較に使った版の同梱図](https://github.com/yuyu1815/task_bers/tree/f82749e71d38dada7ea7c619af9e1733b92595b4/docs)を参照。

![TenBar v0.2.0 の下置きタスクバー。左からスタート、検索、タスクビュー、アプリ、通知領域](before/bar.png)

```text
左端                  アプリ                     時計の左        右端
▥  [ 検索       ]  ▣   ● ● ● ●    ────────────   ∧  ◌  ◖  A   14:30  □ │
↑                    ↑                         ↑            ↑
外枠は近い             窓別ボタンがない          最優先         余白が広い
マークが少し大きい       下線と重なりはある          中身が異なる    開くと差がある
```

| 先に見る場所 | 操作 | v0.2.0 で目につく差 | 見比べる Windows 10 の図 |
|---|---|---|---|
| **1　通知領域** | ∧ を開く | 設定への大きなボタンが6個。常駐アイコンを出し入れできない | [dynabook 図1・2](https://dynabook.com/assistpc/faq/pcdata2/018085.htm) |
| **2　バーの設定** | 空白を右クリック | 長い一覧に設定が集中。通知領域の2つの設定画面がない | [右クリック](https://hamachan.info/win10/win/kensaku.html)・[設定](https://dynabook.com/assistpc/faq/pcdata2/017492.htm) |
| **3　スタートと検索** | Windows キー相当 → 文字入力 | 大枠は近い。文字の太さ、タイルの種類、検索を開いた直後の配置が違う | [スタート](https://win10.hatenablog.com/entry/2023/05/25/%E3%82%B9%E3%82%BF%E3%83%BC%E3%83%88/%E3%83%A1%E3%83%8B%E3%83%A5%E3%83%BC%E3%82%92%E5%9B%B3%E8%A7%A3%E3%80%82)・[検索](https://hamachan.info/win10/win/kensaku.html) |
| **4　右の各ボタン** | 音量・時計・吹き出しを開く | 機器名、予定の展開、通知本文、クイック操作の編集に差がある | [デスクトップの各部](https://win10.hatenablog.com/entry/2023/05/25/%E3%83%87%E3%82%B9%E3%82%AF%E3%83%88%E3%83%83%E3%83%97%E3%82%92%E5%9B%B3%E8%A7%A3)・[アクション センター](https://win10.hatenablog.com/entry/2023/05/26/%E3%82%A2%E3%82%AF%E3%82%B7%E3%83%A7%E3%83%B3%E3%82%BB%E3%83%B3%E3%82%BF%E3%83%BC%E3%81%AE%E7%AE%A1%E7%90%86) |
| **5　複数の窓** | ホバー・切り替え・端でプレビュー | アプリ名と窓タイトル、サムネイルの寸法、右端のホバー中の窓の扱いに差がある | [Microsoft の Windows 10 欄](https://support.microsoft.com/ja-jp/windows/experience/personalization/customize-the-taskbar-in-windows) |

**図と数字の読み方**　「観察」は公開画像と同梱 PNG の比較。「コード」は v0.2.0 の挙動または座標計算。「条件付き」は設定や機器で変わる部分。「案」は今後確かめる目標。Windows 側は公開画像の px、TenBar はコード上の pt。バー高40 px と 40 pt を基準にした。配布画像の倍率が明記されていないときは、100% と断定しない。JPEG、注釈、切り抜き、文字の縁には数 px の誤差がある。Microsoft の複数バージョン共通記事では **Windows 10 欄** を参照した。

## 1　通知領域の違い

| TenBar の ∧ と右端 | Windows 10 の配置を図にすると |
|---|---|
| ![TenBar の右端](before/right.png) | 常駐アイコンとシステムアイコンが時計の左に並ぶ |
| ![TenBar は見出しとラベル付きの設定ボタンを表示](before/tray.png) | [22H2 の6件例](https://dynabook.com/assistpc/faq/pcdata2/images2/018085b.png) は3列×2段。[別の22H2の7件例](https://cdn-ak.f.st-hatena.com/images/fotolife/T/Twogie-M/20230525/20230525154118.png) は3列×3段。名前は常時並ばず、見出しもない |

```text
      Windows 10 の6件例               TenBar の6件
                                    ┌──────────────────────┐
                                    │ システム トレイ      │
        ┌─────────────┐             │ Wi-Fi   BT    音量   │
        │  ●   ◍   ◆  │             │                      │
        │  ♧   ☁   ◇  │             │ 通知   設定   バー   │
        └──────┬──────┘             └───────────┬──────────┘
               ∧                                ∧
      高さ40換算で約120×80                   272×202
```

**観察**　[22H2 のメーカー公式図2](https://dynabook.com/assistpc/faq/pcdata2/018085.htm) はバー高50、マスの中心間隔も約50。高さ40に換算すると約40。別の[22H2 の7件例](https://win10.hatenablog.com/entry/2023/05/25/%E3%83%87%E3%82%B9%E3%82%AF%E3%83%88%E3%83%83%E3%83%97%E3%82%92%E5%9B%B3%E8%A7%A3)の切り抜きは116×122、中心間隔40、絵柄はおよそ16。[20H2 の補助図](https://hamachan.info/WordPress2019/wp-content/uploads/2017/01/tuuti20h2-8.png)では ∧ の直上に120×120の面がある。6件と7件の観察だけから全件数の列数は決められない。

**コード**　[render.rs 279–316](https://github.com/yuyu1815/task_bers/blob/f82749e71d38dada7ea7c619af9e1733b92595b4/src/render.rs#L279) は80×70のセルを横84、縦74間隔で並べる。中身は固定の設定リンク。ヒントは隠れた項目があるように読める。[ui.rs 487・818・1125–1244](https://github.com/yuyu1815/task_bers/blob/f82749e71d38dada7ea7c619af9e1733b92595b4/src/ui.rs#L818) ではバー上をキーで移動できるが、∧ 内の6件は矢印・Enter が参照する配列に入らない。[layout.rs 190–213](https://github.com/yuyu1815/task_bers/blob/f82749e71d38dada7ea7c619af9e1733b92595b4/src/layout.rs#L190) ではバー長720、660、540、480未満で順に入力、通信、音量、吹き出しが省かれ、∧ に移らない。

**案**　Mac 上部の対応する常駐項目を選んで置く。∧ と右端の間で往復、順番の変更、再起動後の復元を一続きで検証する。[Microsoft が説明する移動操作](https://support.microsoft.com/ja-jp/windows/experience/personalization/customize-the-taskbar-in-windows)と [Mac の実現条件を調べた別紙](tray-research.md)を参照。6件は約120×80、7件は約120×120を最初の照合例とする。ホバー時の名前、左右クリック、矢印、Enter、Esc を含めて確認する。

### 時計の前後でどれだけ広がるか

**観察**　各絵柄の中心から次の絵柄の中心までを測った。日付は下段文字の中心。両端にある他アプリや天気の有無を比較から外した。

| 画像 | 通信 → 音量 | 音量 → A | A → 日付 | 日付 → 吹き出し | 通信 → 吹き出し |
|---|---:|---:|---:|---:|---:|
| [22H2・297×40](https://cdn-ak.f.st-hatena.com/images/fotolife/T/Twogie-M/20230526/20230526061107.jpg) | 23 | 23 | 46.5 | 54.5 | **147** |
| [22H2・700×230の下50を高さ40に換算](https://dynabook.com/assistpc/faq/pcdata2/images2/018085a.png) | 22.8 | 24 | 48.4 | 56.4 | **151.6** |
| [TenBar・255×40](before/right.png) | 25.5 | 32 | 61.5 | 68.5 | **187.5** |

```text
通信から吹き出しまでの距離    1目盛り ≈ 5 pt
22H2 例 1    █████████████████████████████           147
22H2 例 2    ██████████████████████████████          151.6
TenBar       ██████████████████████████████▒▒▒▒▒▒▒▒  187.5
                                           ↑
                                 余白の差は約36〜41 pt
```

Wi-Fi と有線で絵柄は異なる。Windows の2例に対して **約36〜41 pt 広い**。差は主に入力と時計の両側にある。TenBar の標準幅は通信24、音量30、入力32、時計90、通知46。試す値は順に24、24、24、72〜74、38前後。秒・曜日・長い日付・大きい文字のときは時計の文字幅を優先する。[時計の描画](https://github.com/yuyu1815/task_bers/blob/f82749e71d38dada7ea7c619af9e1733b92595b4/src/render.rs#L80)は標準2段、小型1段、横2段以上で曜日を含む3段に対応済み。[時刻の書式](https://github.com/yuyu1815/task_bers/blob/f82749e71d38dada7ea7c619af9e1733b92595b4/src/calendar.rs#L29)は24時間、時の先頭ゼロあり。Windows の「6:09」は地域設定に依存する一例。

## 2　右クリックと「個人用設定 → タスク バー」

```text
空白を右クリック                タスク バーの設定             下へスクロール
┌─────────────┐           ┌─────────┬─────────────────┐
│ 検索      › │           │ ホーム  │ タスク バー     │        通知領域
│ 表示項目    │           │ 検索欄  │ ロックする      │      ┌ 表示するアイコンを選択
│ 窓の整列    │           │         │ [ ●] オン       │      │   → 常にすべて + 個別の表示
│ 固定        │           │ 個人設定│ 自動的に隠す    │ ───→ ┤
│ ⚙ 設定      │ ────────→ │ ▌バー   │ [● ] オフ       │      └ システム アイコンのオン/オフ
└─────────────┘           └─────────┴─────────────────┘          → 時計・音量などの有効化
```

**観察**　[22H2 の右クリック例](https://hamachan.info/WordPress2019/wp-content/uploads/2017/01/582kensaku104.png) では本体の幅は約329 px、検索の子メニューの幅は約259 px。文字は左端から約35、標準行間32。区切り線、選択印、右矢印、末尾の歯車で整理している。［検索］をはじめ表示項目をその場で切り替え、詳しい設定は別画面に進む。

**コード**　[TenBar の右クリック](https://github.com/yuyu1815/task_bers/blob/f82749e71d38dada7ea7c619af9e1733b92595b4/docs/settings.png)は298×760、[アプリメニュー](https://github.com/yuyu1815/task_bers/blob/f82749e71d38dada7ea7c619af9e1733b92595b4/docs/jump.png)は298×283。[menu/flyout.rs 14・50–73・359–428](https://github.com/yuyu1815/task_bers/blob/f82749e71d38dada7ea7c619af9e1733b92595b4/src/menu/flyout.rs#L50) で親子とも幅298、有効行34、文字は左端から43。高さが足りないと行だけ縮む。[menu.rs 415–543](https://github.com/yuyu1815/task_bers/blob/f82749e71d38dada7ea7c619af9e1733b92595b4/src/menu.rs#L415) にテーマ、キー、ガイド、終了なども集まる。よく使う操作を右クリックに残し、細かな調整は設定へ送る。TenBar 独自の終了・強制終了も[個別の窓を閉じる操作](https://github.com/yuyu1815/task_bers/blob/f82749e71d38dada7ea7c619af9e1733b92595b4/src/menu.rs#L260)と区別して残す。エクスプローラーやタスク マネージャーは対象外。

**右クリックの対象による違い**

| 対象 | Windows 10 22H2 | TenBar v0.2.0 |
|---|---|---|
| スタート | [クイックリンクメニューの図1](https://dynabook.com/assistpc/faq/pcdata2/016727.htm) は小さな文字、アクセスキー、区切り、下部の電源用サブメニューとデスクトップ。検索欄を288に換算するとメニューの幅は約282、行間約32 | [298×368の図](https://github.com/yuyu1815/task_bers/blob/f82749e71d38dada7ea7c619af9e1733b92595b4/docs/winx.png) では冒頭2つに絵柄が付き、末尾はガイドと TenBar 終了。[電源メニューは別](https://github.com/yuyu1815/task_bers/blob/f82749e71d38dada7ea7c619af9e1733b92595b4/src/menu.rs#L381)。Mac 側で使える項目をまとめ、デスクトップ表示を下端に寄せる |
| アプリ | [ジャンプリストの図2](https://dynabook.com/assistpc/faq/pcdata2/016800.htm) はピン留め、よく使う項目、アプリ操作が縦に並ぶ。この例の幅は検索欄を288に換算すると約256。項目はアプリと設定に依存 | [窓の一覧は条件付きで最大5件](https://github.com/yuyu1815/task_bers/blob/f82749e71d38dada7ea7c619af9e1733b92595b4/src/menu.rs#L118)。タスク、アプリ起動、ピン留め、終了に対応。よく使う項目を追加するなら、利用者が選んだ対象を優先する |

### 設定画面の配置見本

| 日本語版22H2の図 | 読み取れる配置 | 実装で比較する目安 |
|---|---|---|
| [上部・図5](https://dynabook.com/assistpc/faq/pcdata2/017492.htm)・[上部・図7](https://dynabook.com/assistpc/faq/pcdata2/images2/018085g.png) | 左は検索欄と個人用設定の一覧。右は見出し、項目名、その下に横長スイッチと状態。長い説明は折り返す | 左幅320、本文開始344、見出し上端60、1行の設定は縦約66間隔。選択中の左端に青線 |
| [スクロール後・図8](https://dynabook.com/assistpc/faq/pcdata2/images2/018085h.png) | タスク バーの位置とボタン結合の下に「通知領域」。青いリンク2本が続き、その下はマルチ ディスプレイ | 左ナビと大見出しを残し本文をスクロール。選択欄の高さ32、リンク間40 |
| [表示選択・図9〜12](https://dynabook.com/assistpc/faq/pcdata2/018085.htm) | 左ナビが消え、戻る、ホーム、タイトル。一括表示と個別表示。各行にアイコン、名前、状態、スイッチ | 左余白約24、アイコン40、文頭約76、スイッチ開始約320、幅44×高さ20、縦60間隔。一括表示オン時は個別を薄く表示 |
| [システム・図8](https://dynabook.com/assistpc/faq/pcdata2/018084.htm) | 時計・音量・ネットワーク・電源・入力など。上の一括スイッチと各行の説明が省かれる | 同じ左端、行高、スイッチ位置。対応する機器・機能の項目だけ配置 |

**換算の根拠**　dynabook の図7〜12 は配布原寸700×462。左ナビ幅約218とスイッチ幅約30を、[20H2 の同じ画面](https://hamachan.info/win10/win/tuti.html)の幅320と44に合わせて約0.68倍の画像と推定。実機の倍率は不明。幅の狭い子ページでは余白が約16に詰まる例もある。スイッチの右側には「オン／オフ」を置き、狭いときは名前側を縮める。TenBar 固有の認証・キー・起動設定も実際に操作可能な入口を残す。

## 3　左端、スタート、検索

### 外枠を維持して絵柄だけ調整できる

[22H2 のライト表示](https://hamachan.info/WordPress2019/wp-content/uploads/2017/01/582kensaku101.png) 494×112の下40と [TenBar の同梱図](before/bar.png) 1200×40を左上基準で比較した。[22H2 の暗い表示例](https://cdn-ak.f.st-hatena.com/images/fotolife/T/Twogie-M/20230525/20230525152857.png)にも同じ境界がある。

| 要素 | Windows 10 の左端〜右端 | TenBar の左端〜右端 | 見直す場所 |
|---|---:|---:|---|
| スタートの当たり幅に相当する領域 | 0〜47 | 0〜47 | 幅48を維持 |
| 白い検索欄 | 48〜335 | 48〜335 | 幅288を維持 |
| 旗の絵柄 | 16〜31 | 15〜32 | 中心を保ち18から16へ |
| 虫眼鏡 | 60〜75 | 62〜78 | 中心を約2.5左へ |
| 「ここに入力して検索」 | 89〜198 | 93〜205 | 左端を約4左へ、文字幅と基線も試す |
| タスク ビューの絵柄 | 352〜367 | 349〜369 | Windows 例は右側の線が分かれた非対称形。TenBar は左右対称の窓 |

[layout.rs 219–232](https://github.com/yuyu1815/task_bers/blob/f82749e71d38dada7ea7c619af9e1733b92595b4/src/layout.rs#L219) は横1段、標準、幅900以上で検索欄を表示し、小型や縦ではアイコンに切り替わる。[render.rs 48–75](https://github.com/yuyu1815/task_bers/blob/f82749e71d38dada7ea7c619af9e1733b92595b4/src/render.rs#L48) と [paint.rs 115–141](https://github.com/yuyu1815/task_bers/blob/f82749e71d38dada7ea7c619af9e1733b92595b4/src/paint.rs#L115) に当たり幅とは別の描画寸法がある。検索欄の右の季節の絵は[検索ハイライトを切り替えられる](https://hamachan.info/win10/win/kensaku.html)ため、ない状態も正しい。

### スタート

| TenBar v0.2.0 | Windows 10 22H2 で見る位置 |
|---|---|
| ![TenBar のスタート](before/start.png) | [日本語版の実画面と解説](https://win10.hatenablog.com/entry/2023/05/25/%E3%82%B9%E3%82%BF%E3%83%BC%E3%83%88/%E3%83%A1%E3%83%8B%E3%83%A5%E3%83%BC%E3%82%92%E5%9B%B3%E8%A7%A3%E3%80%82)・[647×638の注釈付き図](https://cdn-ak.f.st-hatena.com/images/fotolife/T/Twogie-M/20230525/20230525122251.jpg)の左下の丸いアカウント、アプリ一覧のフォルダー矢印と「新規」、右側の複数アプリが入ったタイルに注目 |

**ほぼ一致**　TenBar は648×638。比較図も最初のタイルは左324、上48、100角、次まで104。左のリストは36間隔。左の操作列は[展開](https://github.com/yuyu1815/task_bers/blob/f82749e71d38dada7ea7c619af9e1733b92595b4/docs/rail.png)、[文字索引](https://github.com/yuyu1815/task_bers/blob/f82749e71d38dada7ea7c619af9e1733b92595b4/docs/alphabet.png)、[幅変更](https://github.com/yuyu1815/task_bers/blob/f82749e71d38dada7ea7c619af9e1733b92595b4/docs/wide.png)がある。[launcher.rs 6–10・80–115](https://github.com/yuyu1815/task_bers/blob/f82749e71d38dada7ea7c619af9e1733b92595b4/src/launcher.rs#L80)、[ui/launch.rs 494–609](https://github.com/yuyu1815/task_bers/blob/f82749e71d38dada7ea7c619af9e1733b92595b4/src/ui/launch.rs#L494)を参照。1 px の全体幅差は切り抜き誤差の範囲。

**差**　「最近追加されたもの」の白い字幅は公開図で約94、TenBar で約107。一覧の文字には太さと基線にも差が見える。右側は[6件単位の固定見出し、100角のタイル](https://github.com/yuyu1815/task_bers/blob/f82749e71d38dada7ea7c619af9e1733b92595b4/src/ui/launch.rs#L609)と[パスの配列](https://github.com/yuyu1815/task_bers/blob/f82749e71d38dada7ea7c619af9e1733b92595b4/src/model.rs#L89)で構成。[Windows 10 のタイル整理](https://support.microsoft.com/ja-jp/windows/experience/personalization/customize-the-windows-start-menu)にあるフォルダー、任意の命名、全画面表示は表現できない。優先するなら、既存の中タイル配置を保ったままフォルダー化と名前変更、その次に大小や横長。おすすめ、広告、特定のアプリ、実名や顔写真は一致判定から外す。

### 検索

```text
22H2 の一例　入力前                  TenBar　入力前
┌──────────┬────────────────┐        ┌──────────────────────┐
│ おすすめ │ 上位のアプリ   │        │ 上位のアプリ         │
│  ● …     │   ■   ■   ■    │        │   ■   ■   ■   ■   ■  │
│  ● …     │   ■   ■   ■    │        ├──────────────────────┤
│  ● …     │ 話題の検索     │        │ 最近のアクティビティ │
└──────────┴────────────────┘        └──────────────────────┘
```

[22H2 の検索例](https://hamachan.info/win10/win/kensaku.html)では上部に「その他」と閉じる ×。アプリは右の3列×2段。[別の Windows 10 の例](https://www2.mouse-jp.co.jp/ssl/user_support2/sc_faq_documents.asp?FaqID=35394)では横5列があり、[TenBar のホーム](https://github.com/yuyu1815/task_bers/blob/f82749e71d38dada7ea7c619af9e1733b92595b4/src/ui/launch.rs#L734)は後者に近い。検索画面は更新時期、接続、設定で変わる。公開図は728×465に縮小されているため絶対幅は比較しない。入力後の[左右に分かれた候補と詳細](https://github.com/yuyu1815/task_bers/blob/f82749e71d38dada7ea7c619af9e1733b92595b4/docs/search.png)は既にある。検索結果を端末内に限ったまま、上部の × と狭いときの「その他」を優先する。

## 4　右側のボタンを開いたとき

| ボタン | Windows 10 22H2 の観察 | TenBar v0.2.0 と改善案 |
|---|---|---|
| 音量 | [360×100の図](https://cdn-ak.f.st-hatena.com/images/fotolife/T/Twogie-M/20230525/20230525155845.png) は上段に出力機器名。下段にスピーカー、細い線、白い丸端のつまみ、数値 | [344×118の図](https://github.com/yuyu1815/task_bers/blob/f82749e71d38dada7ea7c619af9e1733b92595b4/docs/sound.png)は上段がサウンド設定。線は高さ3、つまみは青い8×25の長方形。まず機器名を実値で表示し、固定音量の機器への[案内](https://github.com/yuyu1815/task_bers/blob/f82749e71d38dada7ea7c619af9e1733b92595b4/src/render.rs#L820)を維持 |
| 通信 | [22H2 の通信パネル](https://win10.hatenablog.com/entry/2023/05/25/%E3%83%87%E3%82%B9%E3%82%AF%E3%83%88%E3%83%83%E3%83%97%E3%82%92%E5%9B%B3%E8%A7%A3) は接続中の行を強調。周囲のネットワーク、下部のクイック操作が続く | [接続種別は実値](https://github.com/yuyu1815/task_bers/blob/f82749e71d38dada7ea7c619af9e1733b92595b4/src/status.rs#L60)。[メニュー](https://github.com/yuyu1815/task_bers/blob/f82749e71d38dada7ea7c619af9e1733b92595b4/src/menu.rs#L349)は状態と設定への2リンク。取得できる接続情報から優先し、強度や接続先は推測表示しない |
| 入力 | [日本語 IME の例](https://cdn-ak.f.st-hatena.com/images/fotolife/T/Twogie-M/20230525/20230525160017.png) は選択中のモード、ショートカット、機能の一覧 | [Mac の実際の入力ソース選択](https://github.com/yuyu1815/task_bers/blob/f82749e71d38dada7ea7c619af9e1733b92595b4/src/menu.rs#L363)がある。日本語の入力状態が取れる範囲で現在の状態を強調。機能が対応しない項目は省く |
| 時計 | [360×725の図](https://cdn-ak.f.st-hatena.com/images/fotolife/T/Twogie-M/20230525/20230525160302.png) は上段の時刻、日付、月、曜日、6週、下に予定と折りたたみがある | [360×456の図](https://github.com/yuyu1815/task_bers/blob/f82749e71d38dada7ea7c619af9e1733b92595b4/docs/calendar.png) は月の部分まで。日付の間隔は双方とも横48、縦42。日付の中心は Windows で上から約215〜425、TenBar は211〜421。時刻の字の高さは約34対29。時刻を細めて少し大きくし、月の下の予定欄は任意にする。[日付描画](https://github.com/yuyu1815/task_bers/blob/f82749e71d38dada7ea7c619af9e1733b92595b4/src/render.rs#L504) |
| 吹き出し | [通知がない例](https://win10.hatenablog.com/entry/2023/05/26/%E3%82%A2%E3%82%AF%E3%82%B7%E3%83%A7%E3%83%B3%E3%82%BB%E3%83%B3%E3%82%BF%E3%83%BC%E3%81%AE%E7%AE%A1%E7%90%86)は右上に管理リンク。中央に空の状態、下端にクイック操作。[Microsoft の編集手順](https://support.microsoft.com/ja-jp/windows/experience/personalization/customize-the-taskbar-in-windows)では追加・削除・並べ替えができる | [TenBar の図](https://github.com/yuyu1815/task_bers/blob/f82749e71d38dada7ea7c619af9e1733b92595b4/docs/actions.png)も幅396、横4列、88×64のボタン、隙間4。展開・折りたたみあり。[上部は権限と起動状態、下部は固定12件](https://github.com/yuyu1815/task_bers/blob/f82749e71d38dada7ea7c619af9e1733b92595b4/src/render.rs#L622)。設定へ権限の入口を確保し、管理リンクを右上に。編集できる操作を下に置き、受け取れる通知の範囲を明示 |

**条件付き**　カレンダーの予定欄やクイック操作の展開状態は一定しない。Mac の全アプリの通知や予定を取得できるとは仮定しない。通知を読めないときと実際に0件のときを区別する。天気・ニュース・会議ボタン・電池・Copilot の有無も、更新、機器、設定で異なる。[2023年の例](https://win10.hatenablog.com/entry/2023/05/25/%E3%83%87%E3%82%B9%E3%82%AF%E3%83%88%E3%83%83%E3%83%97%E3%82%92%E5%9B%B3%E8%A7%A3)と[2024年の例](https://dynabook.com/assistpc/faq/pcdata2/018085.htm)を参照。

## 5　アプリと窓、ホバー時の差

![2件の窓の見本。右の窓は閉じるボタンにポインターを置いた状態](before/hover.png)

**既にある動き**　[ボタン幅50、小型42](https://github.com/yuyu1815/task_bers/blob/f82749e71d38dada7ea7c619af9e1733b92595b4/src/layout.rs#L170)。[render.rs 127–175](https://github.com/yuyu1815/task_bers/blob/f82749e71d38dada7ea7c619af9e1733b92595b4/src/render.rs#L127) には起動中の下線、前面の背景、押下時の縮小、複数窓を表す重なりがある。背後の帯はホバー時に4から6へ広がる。[プレビュー](https://github.com/yuyu1815/task_bers/blob/f82749e71d38dada7ea7c619af9e1733b92595b4/src/render.rs#L428)はタイトル、アイコン、窓の縦横比を保った縮小図とホバー時の × を持つ。閉じる対象の取得状況に応じて × を出し、画面収録できない場合や最小化中は代わりの表示を持つ。

| 体験 | 残る差 | 確かめ方 |
|---|---|---|
| 1アプリに3つの窓 | [Windows 10 の結合設定](https://support.microsoft.com/ja-jp/windows/experience/personalization/customize-the-taskbar-in-windows)には常にまとめる、満杯のとき、まとめないの3通り。TenBar の[グループ化](https://github.com/yuyu1815/task_bers/blob/f82749e71d38dada7ea7c619af9e1733b92595b4/src/model.rs#L233)はアプリのパス単位。[ラベル](https://github.com/yuyu1815/task_bers/blob/f82749e71d38dada7ea7c619af9e1733b92595b4/src/render.rs#L153)はアプリ名 | 別タイトルの3窓を用意し、結合なしでは3つのボタンで正しい窓へ。幅不足のときの変化も確認 |
| 起動中の追加表示 | [Microsoft のタスクバー仕様](https://learn.microsoft.com/en-us/windows/win32/shell/taskbar-extensions)には進み具合、アイコン上の小さな印、サムネイル内の操作ボタンがある。対応アプリに依存 | TenBar で起動中を示す下線と進捗を区別する。状態を取れるアプリでのみ、未読・進捗・操作の追加を検討する |
| サムネイルの形 | [旧版Windows 10の補助図](https://www.pasoble.jp/windows/10/088160.html)では単窓例が約214×182。TenBar は基本1枚230×170、外側を含めて238×178。[一度に最大6件](https://github.com/yuyu1815/task_bers/blob/f82749e71d38dada7ea7c619af9e1733b92595b4/src/ui.rs#L623)、以降はページ切替 | 縦長・横長を混ぜ、余白、題名、× への移動距離を比較。旧版の1例を固定寸法として採用しない |
| タスク ビュー | [22H2 の図](https://win10.hatenablog.com/entry/2023/05/25/%E3%83%87%E3%82%B9%E3%82%AF%E3%83%88%E3%83%83%E3%83%97%E3%82%92%E5%9B%B3%E8%A7%A3) では左上に仮想デスクトップ用の入口があり、その下に窓が並ぶ。[TenBar](https://github.com/yuyu1815/task_bers/blob/f82749e71d38dada7ea7c619af9e1733b92595b4/docs/view.png)は上部に大見出しとデスクトップ表示・閉じるがあり、カードを[中央に配置](https://github.com/yuyu1815/task_bers/blob/f82749e71d38dada7ea7c619af9e1733b92595b4/src/render.rs#L378) | 1・2・7窓で左上から並べた案と比べる。Mac の仮想デスクトップを操作できない場合、その操作を示す飾りは置かない |
| 右端でのデスクトッププレビュー | [Windows の説明](https://support.microsoft.com/ja-jp/windows/experience/personalization/customize-the-taskbar-in-windows)は端に合わせて一時表示。TenBar は[初期オフ](https://github.com/yuyu1815/task_bers/blob/f82749e71d38dada7ea7c619af9e1733b92595b4/src/model.rs#L159)。オンの場合は[ホバーから](https://github.com/yuyu1815/task_bers/blob/f82749e71d38dada7ea7c619af9e1733b92595b4/src/ui.rs#L784)[実際の非表示や最小化、復帰時に前面化](https://github.com/yuyu1815/task_bers/blob/f82749e71d38dada7ea7c619af9e1733b92595b4/src/ui.rs#L554)が走る | ホバーだけで元の前後順、フォーカス、元々最小化していた窓の状態が変わらないかを優先検証。窓サムネイルの拡大プレビューとは別の処理 |

### タイミングは比較用の出発点

```text
アイコンに入る ── 380 ms ──→ サムネイル ── その上で 420 ms ──→ 窓の拡大表示
                           ├ 隣に移って 90 ms → 隣のグループ
                           └ 離れて約 320 ms → 閉じる
スタートの左列 ── 460 ms ──→ ラベルを展開
```

数値はすべて **TenBar のコード上の初期値・判定値**。Windows の静止画から時間は測れない。[ホバー判定](https://github.com/yuyu1815/task_bers/blob/f82749e71d38dada7ea7c619af9e1733b92595b4/src/ui.rs#L918)、[拡大プレビュー](https://github.com/yuyu1815/task_bers/blob/f82749e71d38dada7ea7c619af9e1733b92595b4/src/ui/peek.rs#L16)、[左列](https://github.com/yuyu1815/task_bers/blob/f82749e71d38dada7ea7c619af9e1733b92595b4/src/ui/launch.rs#L494)を参照。窓の拡大は画面収録可・非最小化などの条件下で、画像を約850 ms 間隔で更新する。拡大中の[暗い重ね表示と水色の枠](https://github.com/yuyu1815/task_bers/blob/f82749e71d38dada7ea7c619af9e1733b92595b4/docs/peek.png)は、動く窓では古い絵が見える可能性がある。

[開くときの移動量](https://github.com/yuyu1815/task_bers/blob/f82749e71d38dada7ea7c619af9e1733b92595b4/src/ui.rs#L515)はスタート・検索22、アクション センターは右から26、他の多くは7。[panel.rs 264–333](https://github.com/yuyu1815/task_bers/blob/f82749e71d38dada7ea7c619af9e1733b92595b4/src/panel.rs#L264) で大きい移動は155 ms、小さい移動は95 ms、透明度も変化。「視差効果を減らす」「透明度を下げる」に対応する。照合には同じ画面更新頻度で、隣を横切る、斜めにサムネイルへ移す、すぐ Esc、閉じる途中で再度開く場面を録画し、静止図と別に判定する。

## 6　文字、テーマ、狭い画面

- **文字**　[Microsoft によると Windows 10 の日本語 UI は Yu Gothic UI](https://learn.microsoft.com/en-us/globalization/input/font-support)。TenBar は[Mac のシステムフォント](https://github.com/yuyu1815/task_bers/blob/f82749e71d38dada7ea7c619af9e1733b92595b4/src/paint.rs#L64)と[中央寄せ・末尾省略](https://github.com/yuyu1815/task_bers/blob/f82749e71d38dada7ea7c619af9e1733b92595b4/src/paint.rs#L373)。手元のフォントで、検索文、日付、スタートの見出し、時計をそれぞれ調整する。字幅・上端・下端を比べ、全文字を一律に縮めない。
- **色**　[Windows 10 ではアクセント色、明暗、透明効果が変わる](https://support.microsoft.com/ja-jp/windows/experience/personalization/personalize-your-colors-in-windows)。TenBar は[明暗2組と固定の青](https://github.com/yuyu1815/task_bers/blob/f82749e71d38dada7ea7c619af9e1733b92595b4/src/paint.rs#L9)に加え、[スタート](https://github.com/yuyu1815/task_bers/blob/f82749e71d38dada7ea7c619af9e1733b92595b4/src/ui/launch.rs#L517)と[検索](https://github.com/yuyu1815/task_bers/blob/f82749e71d38dada7ea7c619af9e1733b92595b4/src/ui/launch.rs#L734)に個別の背景色を持つ。暗いときの青みは、無彩色の背景と透明効果オフで比べてから判断する。ホバー、押下、選択、キーの枠を暗・明それぞれで識別できることを確認する。
- **倍率**　同梱画像は[オフスクリーンの例](https://github.com/yuyu1815/task_bers/blob/f82749e71d38dada7ea7c619af9e1733b92595b4/src/ui/shots.rs#L10)。[検索の図](https://github.com/yuyu1815/task_bers/blob/f82749e71d38dada7ea7c619af9e1733b92595b4/src/ui/shots.rs#L302)はパネル668とバー40を合成した高さ708。Windows の100%・125%と Mac の1倍・2倍は独立に記録し、Mac 側は論理座標を揃えてから比較する。40 pt のバーなら2倍の撮影画像で80 px。1本線のにじみとマウスの当たり範囲は分けて確認する。

### 座標から分かる条件付きの欠け

これらは[画面内に外枠を収める処理](https://github.com/yuyu1815/task_bers/blob/f82749e71d38dada7ea7c619af9e1733b92595b4/src/ui.rs#L414)と内部座標からの計算。実機の再現テストは未実施。

| 例 | 計算で予想される表示 | 合格条件 |
|---|---|---|
| 検索の幅400 pt | [フィルター末尾](https://github.com/yuyu1815/task_bers/blob/f82749e71d38dada7ea7c619af9e1733b92595b4/src/ui/launch.rs#L746)は x316。アカウントの始まりは幅−98で x302。幅414未満でクリック範囲が重なる | 末尾の項目を「その他」にしまい、見た目とクリック範囲の両方が独立する |
| 使用可能な画面高480 pt、下に40 pt×2段 | カレンダーに残る高さは400。[日付の6段目](https://github.com/yuyu1815/task_bers/blob/f82749e71d38dada7ea7c619af9e1733b92595b4/src/render.rs#L550)は y400〜442なので月末が入らない月がある | 6段必要な月の末日まで見えて選べる。例は2026年8月31日 |
| アクション センターに残る高さ280 pt | [権限4行目](https://github.com/yuyu1815/task_bers/blob/f82749e71d38dada7ea7c619af9e1733b92595b4/src/render.rs#L647)は y183〜212。[下端のタイル](https://github.com/yuyu1815/task_bers/blob/f82749e71d38dada7ea7c619af9e1733b92595b4/src/render.rs#L798)は y200からで重なる | 本文をスクロール可能にし、折りたたみ状態でも全操作に到達できる |
| 長い右クリックメニューと低い画面 | [行高の圧縮](https://github.com/yuyu1815/task_bers/blob/f82749e71d38dada7ea7c619af9e1733b92595b4/src/menu/flyout.rs#L63)で文字やアイコンに対し行が小さくなる | 文字と隣の行が重ならず、キーで選択中の項目が画面内に入る |

## 7　改善後に並べて確認する図

| 優先順 | 同じ条件で残す図 | 合格の目安 |
|---|---|---|
| 1 | ∧ の0件、1件、6件、7件、あふれた状態。右端へのドラッグ前後 | 固定の設定ボタンが場所を取らない。欠けた項目がなく、再起動後も配置を保持 |
| 2 | 標準1段と小型、2段、上・左・右、明・暗 | 旗と検索の境界を維持。標準1段の通信から通知までを同じ日付書式で150 pt 前後にし、曜日や秒があっても読める |
| 3 | 空白の右クリック → 設定 → 通知領域の2画面 → 戻る | すべて表示と個別表示、機能の有効・無効が区別でき、戻ってもスクロール位置を保つ |
| 4 | スタート通常、左列展開、文字索引、検索初期、入力後 | 約100角のタイルと左一覧が揃い、文字が切れず、今見えている項目だけを選択できる |
| 5 | 窓1・3・7件、最小化、権限なし、右端に触れて離す | 窓ごとに正しいタイトル、選択、閉じる対象。ホバーだけで作業中の窓を変えない |
| 6 | 時計、音量、通信、通知の空・展開状態 | 取得した状態が正しく見え、未取得の数値・件数・機器を表示しない |

**測り直す場合**　配布画像の表示倍率を変えず、左上を原点にする。明るい文字は RGB 各成分140以上、暗い文字は各成分128未満の画素を各項目の範囲で拾った。両端の平均を絵柄の中心とした。文字の影、強調枠、別のアプリの絵柄は除外。図中の赤枠やオレンジの説明は資料の注釈である。操作の誤発火と再現手順は[操作調査](behavior-research.md)も参照。
