# sokki

SKK の操作感で入力し、文脈を見た連文節変換で漢字にする日本語 IME です。コアは Rust で書いています。

まだ開発中です。macOS では入力ソースとして使えます。手順は [docs/macos.md](docs/macos.md) にあります。ほかの OS の UI (フロントエンド) はまだありません。`sokki` コマンドでコアを試せます。

## SKK との違い

- キー操作は SKK です。大文字で変換の開始と送り仮名の位置を指定します。
- 辞書は Mozc の OSS 辞書と、SKK 辞書 (SKK-JISYO.L) を使います。▽ の読みを SKK-JISYO.L が見出しに持つときは、その語を先に出します。そうでなければ、Mozc のコストで文節に区切ります。abbrev の変換も SKK-JISYO.L で行います。
- 変換は文節に区切った連文節変換です。前後の文節を見て候補を選びます。
- 直前に確定した文節も見ます。sokki が確定した文字列から覚えるので、テキストフィールドは読みません。
- 学習は SKK の個人辞書と同じ形で覚え、直前の文節も覚えます。同じ読みでも、直前の文節によって別の候補が先に来ます。「絵を」のあとの「かく」は「描く」、「手紙を」のあとは「書く」と別々に覚えます。
- 辞書にない語は、▼ で `C-r` を押して登録します。SKK と違い、最後の候補の先で Space を押しても登録は始まりません。登録した語は、その読みだけを変換したときにも、文の途中にも出ます。
- sticky shift はありません。

## 試す

1. `sokki` コマンドをインストールします。

	```sh
	cargo install --path crates/sokki-cli
	```

2. システム辞書を作ります。Mozc の辞書データと SKK-JISYO.L を、それぞれ固定したコミットからダウンロードし、`~/.local/share/sokki/system.dict` (約 59 MB) に書き出します。辞書の形式が変わったときも、このコマンドで作り直します。

	```sh
	sokki dict build
	```

3. 端末で入力します。Ctrl+D で終了すると、学習履歴とユーザー辞書を保存します。

	```sh
	sokki repl
	```

キー列を渡して結果だけを見ることもできます。`sokki keys` は学習履歴を書き換えません。

```sh
sokki keys 'Kyouhaiitenkidesune<space><enter>'
# commit: 今日はいい天気ですね
sokki keys --trace 'Watashinonamae<space><S-left><enter>'
```

直前に確定した文字列で、変換が変わります。

```sh
sokki keys 'Katei<space>'
# view:   [あ] ▼[家庭]
sokki keys 'Kono<C-j>Katei<space>'
# view:   [あ] ▼[過程]
```

## 主なキー

入力中 (▽) と、変換を始める前のキー操作は SKK と同じです。

| キー | 動作 |
| --- | --- |
| 大文字 | ▽ を始める。▽ の中では送り仮名の開始 (`KaKu` で「書く」) |
| `Q` | 空の ▽ を始める |
| `/` | abbrev の ▽ を始める |
| `q`、`C-q` | カタカナ、半角カナに切り替える。▽ ではその文字種で確定する |
| `l`、`L`、`C-j` | ASCII モード、全角英数モード、ひらがなモードに切り替える |
| Space | ▽ の読みを変換する |

abbrev の ▽ には、英字や記号を打ったまま入力します。ローマ字にはしません。

| キー | 動作 |
| --- | --- |
| Space | SKK-JISYO.L で変換する (`/import` で「インポート」)。`/today` や `/now` では日付や時刻を先に出す |
| Enter、`C-j` | 打ったまま確定する |
| `C-q` | 全角で確定する |
| BS | 1 文字消す |
| Esc、`C-g` | ▽ を捨てる |

変換中 (▼) は、一般的な IME と同じキー操作です。Ctrl のキーは macOS の日本語入力に合わせています。

| キー | 動作 |
| --- | --- |
| Space、↓、`C-n` | 次の候補 (候補窓を開く) |
| ↑、`x`、`C-p` | 前の候補 |
| ←、→、`C-b`、`C-f` | 前後の文節に移る |
| Shift+←、Shift+→、`C-i`、`C-o` | 文節を縮める、伸ばす |
| `1`〜`9` (候補ラベル) | 候補窓の候補を選んで、次の文節に移る。最後の文節では確定する |
| Shift+↓、Shift+↑ | 候補窓のページをめくる |
| F6、F7、F8 | ひらがな、カタカナ、半角カナにする |
| `q` | カタカナにする。カタカナのときはひらがなにする |
| `C-r` | 選んでいる文節の読みに語を登録する |
| `X` | 選んでいる候補を忘れる。登録した語なら辞書から消す |
| Enter | 確定する |
| Esc、BS | ▽ に戻る |
| その他のキー | 確定してから、そのキーを入力する |

### 単語登録

▼ で `C-r` を押すと、選んでいる文節の読みに語を登録します。読みは文節の読みそのままです。助詞を含めたくないときは、先に Shift+← で文節を縮めます。

登録する語は、その場で入力します。`Sokkiwotsukau<space><S-left>` のあとに `C-r` を押し、`l` で ASCII モードにして `sokki` と打つと、`▼[そっき: sokki]を使う` と出ます。語の入力は普段の入力と同じで、ひらがなも変換も使えます。中の ▼ でさらに `C-r` を押すと、その読みの登録が始まります。

| キー | 動作 |
| --- | --- |
| Enter | 登録して、その語を選ぶ。次の文節に移り、最後の文節では確定する。語が空なら取り消す |
| Esc、`C-g` | 登録をやめて ▼ に戻る |
| BS | 語を 1 文字消す |

キーはまず語の入力に渡ります。▽ の Enter や Esc は ▽ のものです。入力が使わなかったキーだけが、上の表のキーになります。

送り仮名のある文節では、SKK と同じく語幹を登録します。`HogeRu` で `C-r` を押すと `▼[ほげ*る: ]` と出るので、`歩解` と打ちます。`歩解る` と打っても、末尾の送り仮名は除きます。辞書には `ほげr /歩解/` と入り、「ほげら」「ほげれ」なども「歩解ら」「歩解れ」になります。送り仮名だけの文節では、`C-r` は何もしません。

登録した語を消すには、▼ でその語を選んで `X` を押します。SKK の `X` と同じです。`▼[削除 そっき: sokki (y/n)]を使う` と出るので、`y` で消します。`n`、Esc、`C-g` では消さずに ▼ に戻ります。送り仮名のある語は `▼[削除 ほげ*る: 歩解る (y/n)]` です。

`X` は学習も忘れます。辞書にある語は候補に残り、学習する前の順に戻ります。登録も学習もしていない候補では、`X` は何もしません。消したことは、学習履歴とユーザー辞書を保存するときにファイルに入ります。

`C-r` と `X` は `config.toml` の `[keymap.converting]` の `register` と `purge`、登録の Enter、Esc、BS は `[keymap.registering]`、`y` と `n` は `[keymap.purging]` の `commit` と `cancel` で変えられます。

すべてのキーは [docs/design.md](docs/design.md) にあります。コマンドのキーは設定ファイルで変えられます。

## 設定

XDG Base Directory に置きます。macOS でも同じ場所です。

| パス | 中身 |
| --- | --- |
| `~/.config/sokki/config.toml` | `kana_rule` (かなテーブルのファイル名)、`candidate_labels` (候補窓で候補を選ぶキー)、`convert_triggers` (▽ の変換を始める文字)、`date_formats` と `time_formats` (abbrev で出す日付と時刻の書式)、`[keymap.<文脈>]` (キーバインド) |
| `~/.config/sokki/kana-rule.conf` | かなテーブル。macSKK の `kana-rule.conf` と同じ形式で、`<okuri>` と `<shift>` も使える |
| `~/.local/share/sokki/history.tsv` | 学習履歴。古い形式のファイルは読んで移し、最初の保存のときに `history.tsv.v1.bak` に残す |
| `~/.local/share/sokki/user-dict` | ユーザー辞書。SKK-JISYO と同じ形式の UTF-8 で、`C-r` で登録した語が入る |
| `~/.local/share/sokki/history.tsv.lock`、`user-dict.lock` | 保存のあいだのロック。中身は空。IME と `sokki repl` が同時に保存しても、どちらの学習と登録も残る |

`config.toml` の例です。

```toml
candidate_labels = "asdfjkl"
convert_triggers = "、。"
date_formats = ["%Y-%m-%d", "%-m月%-d日(%a)"]

[keymap.idle]
ascii_mode = ["C-;"]

[keymap.converting]
prev_candidate = ["S-space", "up", "C-p"]
```

- `candidate_labels` は、重複しない印字可能な文字を 1〜9 個並べます。既定は `"123456789"` です。文字の数が候補窓の 1 ページの候補数になります。
- `convert_triggers` に並べた文字が ▽ の読みの末尾に出ると、Space を押さずに変換します。`"、。"` なら、`Kyouhaiitenkidesune.` で「▼今日はいい天気ですね。」になります。文字は読みに含めず、文節のあとに確定します。キーではなく、かなテーブルが出した文字で決まります。`,` をそのまま出し、`z,` で「、」を出すテーブルなら、`z,` で変換します。既定は `""` で、どの文字でも変換しません。
- `date_formats` は、abbrev の `/today`、`/yesterday`、`/tomorrow` で候補の先頭に出す日付の書式です。`time_formats` は `/now` で出す時刻の書式です。書式は strftime の形で、`%a` は「月」〜「日」、`%A` は「月曜日」〜「日曜日」、`%p` は「午前」か「午後」になります。既定は `["%Y-%m-%d", "%Y/%m/%d", "%Y年%-m月%-d日(%a)"]` と `["%H:%M", "%-H時%-M分"]` です。`[]` と書くと出しません。日付と時刻は学習しません。
- `[keymap.<文脈>]` に書いたアクションは、既定のキーを置き換えます。`[]` と書くとキーがなくなります。
- 既定のキーバインドと、文脈ごとに使えるアクションは [crates/sokki-core/src/keymap.toml](crates/sokki-core/src/keymap.toml) にあります。書き方の詳細は [docs/design.md](docs/design.md) の「キーバインド」にあります。

## 開発

```sh
cargo test --workspace
sokki eval evaluation.tsv   # Mozc の src/data/dictionary_oss/evaluation.tsv で変換精度を測る
```

どのコマンドも `--data-dir <dir>` を付けると、`system.dict` と `history.tsv` を `<dir>` で読み書きします。使っている辞書を残したまま、別の辞書を作って試せます。

```sh
sokki dict build --data-dir /tmp/sokki-data
sokki convert --data-dir /tmp/sokki-data かく
```

テストは `crates/sokki-core/testdata/mini/` の小さな辞書を使います。この辞書は `scripts/extract_mini.py` が Mozc のデータから作ります。`SKK-JISYO.json` のかなの見出しは SKK-JISYO.L から写したもので、abbrev の見出しはテストのために手で書いたものです。

macOS の入力メソッドは `macos/` にあり、`crates/sokki-ffi` の UniFFI バインディングでコアを呼びます。Swift のテストは `scripts/build-macos.sh` のあとに実行します。

```sh
scripts/build-macos.sh
swift test --package-path macos
```

## ライセンス

MIT です。`sokki dict build` がダウンロードする Mozc の辞書データには、Mozc と IPAdic のライセンスが適用されます。SKK-JISYO.L には GNU General Public License が適用されます。版は、JSON の `license` の原文で "either version 2, or (at your option) any later version" です。
