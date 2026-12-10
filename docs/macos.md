# macOS で使う

sokki を macOS の入力ソースとして使う手順です。InputMethodKit のアプリ `Sokki.app` をビルドし、`/Library/Input Methods` に入れます。キー操作は `sokki repl` と同じです。

## 必要なもの

- Xcode
- Rust と、Apple 向けの 2 つのターゲット

	```sh
	rustup target add aarch64-apple-darwin x86_64-apple-darwin
	```

## ビルドする

リポジトリのルートで実行します。

```sh
scripts/build-macos.sh
```

`build/Sokki.app` ができます。Apple シリコンと Intel の両方で動くバイナリです。署名は、環境変数 `SOKKI_SIGN_IDENTITY` があればその証明書で、なければアドホックです。

```sh
SOKKI_SIGN_IDENTITY="Apple Development" scripts/build-macos.sh
```

## インストールする

```sh
scripts/install-macos.sh
```

このスクリプトは次のことをします。何度実行しても同じ結果になります。

- `sokki dict check` で辞書を確かめる。`~/.local/share/sokki/system.dict` がないか、形式が古ければ、`sokki dict build` で作る。Mozc の辞書データと SKK-JISYO.L をダウンロードする
- `/Library/Input Methods/Sokki.app` を新しいものに置き換える。管理者のパスワードを聞かれる
- `~/Library/Input Methods/Sokki.app` があれば消す。Sokki が 2 つあると、どちらが使われるか分からなくなるため
- `build/Sokki.app` を LaunchServices から外す。同じバンドル ID のアプリを 1 つにするため
- 動いている Sokki を止める。次に使うときに新しい Sokki が起動する
- 入力ソースとして登録し、5 つの入力モードが登録されたことを確かめる
- Sokki を起動する。macOS 27 では、選んだときにシステムが Sokki を起動できなかった (`LaunchInputMethod() status=-50`)。起動していれば、選んだときにつながる

入力ソースを有効にはしません。次の手順でシステム設定から追加します。

初めて入れたときは、ログアウトしてからログインし直してください。macOS 27 では、ログインし直すまで、システム設定の追加の一覧に Sokki が出ませんでした。

## 入力ソースに追加する

1. **システム設定** > **キーボード** を開きます。
2. **テキスト入力** の **入力ソース** の横にある **編集…** をクリックします。
3. 左下の **+** をクリックします。
4. **日本語** の中の **Sokki** を選び、**追加** をクリックします。
5. 一覧の **Sokki** を選び、使う入力モードにチェックを入れます。モードは **ひらがな**、**カタカナ**、**半角カタカナ**、**英字**、**全角英字** の 5 つです。ひらがなを追加すると、英字も一緒に追加されます。
6. メニューバーの入力メニューから Sokki のモードを選びます。

一覧に Sokki が出ないときは、ログアウトしてからログインし直します。

Sokki のモードを選んでも元の入力ソースに戻るときや、打っても何も起きないときは、Sokki が動いていません。macOS 27 では、選んだときにシステムが Sokki を起動できませんでした。次のコマンドで起動してから選び直します。

```sh
open -g '/Library/Input Methods/Sokki.app'
```

## macOS でのキー

[README の主なキー](../README.md#主なキー) に加えて、次のキーが使えます。

| キー | 動作 |
| --- | --- |
| JIS キーボードのかなキー | ひらがなモードにする |
| JIS キーボードの英数キー | 英字 (ASCII) モードにする |

かなキーと英数キー、入力メニューでのモードの切り替えは、入力中の文字を確定してから切り替えます。学習履歴は、アプリや入力ソースを切り替えて Sokki が非アクティブになったときと、Sokki が終了するときに保存します。

## 前後の文脈

Sokki は変換を始めるときに、アプリのテキストフィールドから前後の文字列を読みます。読んだ文字列で候補を選び、学習します。

- 入力中の文字 (マークされた範囲) の前と後ろを、それぞれ UTF-16 で 30 単位まで読みます。
- マークされた範囲がなければ、選択範囲の前後を読みます。
- アプリがテキストの長さを返せば、その先は読みません。
- 読む範囲の端でサロゲートペアが半分に切れたら、その半分は捨てます。
- 範囲を返さないアプリと、文字列を返さないアプリでは、文脈なしで変換します。

返す範囲と文字列はアプリによって違います。読めたかどうかは、ログで確かめます。

```sh
/usr/bin/log stream --info --predicate 'subsystem == "io.github.gitusp.inputmethod.sokki" AND category == "context"'
```

変換を始めるたびに 1 行出ます。中身は、アプリのバンドル ID、マークされた範囲、選択範囲、テキストの長さ、前後それぞれ何単位読めたかです。文字列そのものはログに出しません。

## 更新する

ビルドとインストールをもう一度実行します。

```sh
scripts/build-macos.sh
scripts/install-macos.sh
```

## キーがそのまま入力されるとき

zsh では `log` がシェルの組み込みコマンドなので、macOS の `log` は `/usr/bin/log` と書きます。

Sokki が辞書や設定を読めないと、すべてのキーをそのままアプリに渡します。ログで原因を確かめます。

```sh
/usr/bin/log show --last 1h --predicate 'subsystem == "io.github.gitusp.inputmethod.sokki"'
```

辞書がないときと、辞書の形式が古いときは、`sokki dict build` を実行します。そのあと `scripts/install-macos.sh` で Sokki を再起動します。

## アンインストールする

1. **システム設定** > **キーボード** > **入力ソース** の **編集…** で **Sokki** を選び、**−** をクリックします。
2. Sokki を止めて、アプリを削除します。

	```sh
	pkill -f 'Input Methods/Sokki.app'
	sudo rm -rf '/Library/Input Methods/Sokki.app'
	```

3. 設定と辞書、学習履歴も消すときは、`~/.config/sokki` と `~/.local/share/sokki` を削除します。
