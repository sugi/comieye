# comieye

<img src="electron/icon.svg" alt="" width="128" height="128" align="right">

[English](README.md)

**爆速コミックリーダー。紙の本のように、パラパラめくれる。**

Space を押し続ければ、200 ページを約 4 秒でめくれます。[^speed]
ZIP、RAR、7z、画像フォルダのほか、自炊した本などの PDF も同じ本棚で読めます。
Linux、macOS、Windows のデスクトップと Web ブラウザに対応。自分専用なので、アカウント登録もクラウドも不要です。

- **キーの長押しで高速にページ送り。** 次のページを先に準備します。速さは標準で毎秒 50 ページで、設定で変えられます。
- **大量の本を管理。** 追加、変更、移動した本をスキャンで検出します。検索は部分一致で、複数の語を入れるとすべてを含む本に絞り込みます。
- **明るさを自動補正。** 黄ばんだ紙や薄い印刷のスキャンを、読むときに見やすく補正します。本ごとの調整もでき、元のファイルは変わりません。
- **読書履歴を記録。** 最後に読んだページ、読書時間、読み終えた回数が残ります。
- **スマートフォンでも閲覧。** `comieye serve` で、同じライブラリをブラウザから使えます。タップとスワイプに対応しています。
- **常駐しません。** ウィンドウを閉じるとプログラムも終了します。

comieye が本のファイルを書き換えることはありません。行う操作は、指示されたときにゴミ箱へ移すことだけです。

これらを実現する技術については、[comieye の売りと仕組み](docs/overview.ja.md)をご覧ください。

[^speed]: Intel UHD 770 を搭載した 1 台のデスクトップ PC で、自動生成した JPEG の ZIP を 3840x2160 で表示して測定しました。
    ソリッド形式の 7z や、文字主体のものなど一部の PDF はこれより遅くなります。詳しくは [Decisions and limits](docs/decisions.md) をご覧ください。

## インストール

- [Linux](#linux)（x86-64、arm64）：apt リポジトリ、`.deb`、`.AppImage`、`.tar.gz`
- [macOS](#macos) 13 以降（Apple silicon）：`.dmg`
- [Windows](#windows) 10 以降（x86-64）：インストーラー

### Linux

Debian 12 以降と Ubuntu 24.04 以降では、apt のリポジトリを追加します。以後は `sudo apt update && sudo apt upgrade` で comieye も更新されます。

```sh
sudo apt update && sudo apt install ca-certificates curl &&
sudo curl -fsSL -o /usr/share/keyrings/comieye.asc \
  https://github.com/sugi/comieye/releases/latest/download/comieye.asc &&
echo 'deb [signed-by=/usr/share/keyrings/comieye.asc] https://github.com/sugi/comieye/releases/latest/download ./' |
  sudo tee /etc/apt/sources.list.d/comieye.list &&
sudo apt update && sudo apt install comieye
```

パッケージを直接使う場合は、[リリースページ](https://github.com/sugi/comieye/releases)からパッケージをダウンロードしてください。

| ファイル | 使い方 |
|---|---|
| `.deb` | apt と同じパッケージ（リポジトリを追加しないと更新されません）：`sudo apt install ./comieye_*.deb` |
| `.AppImage` | その他のディストリビューション：`chmod +x comieye-*.AppImage` のあと、そのまま起動 |
| `.tar.gz` | 展開して、中の `comieye` を起動。Ubuntu 24.04 など、ユーザー名前空間を制限している環境では起動できないことがあります。その場合は `.deb` を使ってください |

arm64 では、名前に `arm64` が入ったファイルを使ってください。

以下のコマンド例は `comieye` で始まります。AppImage と `tar.gz` では、そのファイルのパスに読み替えてください。

### macOS

[最新リリース](https://github.com/sugi/comieye/releases/latest)から `comieye-*-arm64.dmg` をダウンロードして開き、comieye を「アプリケーション」にドラッグします。初回の起動時に、インターネットから入手したアプリであることの確認が出たら、「開く」を選んでください。
自動更新はありません。新しいバージョンは上書きでインストールしてください。

ターミナルでは、`comieye` の代わりに `/Applications/comieye.app/Contents/MacOS/comieye` と入力してください。

### Windows

[最新リリース](https://github.com/sugi/comieye/releases/latest)から `comieye-*-setup.exe` をダウンロードして実行します。使用中のアカウントにだけインストールされます。
自動更新はありません。新しいバージョンは上書きでインストールしてください。

インストーラーには署名がないため、「WindowsによってPCが保護されました」と表示されることがあります。「詳細情報」を選び、「実行」を押すと起動します。
ファイルのチェックサムは、同じリリースの `SHA256SUMS` にあります。PowerShell の `Get-FileHash` の結果と比べてください。

PowerShell では、`serve` や `scan` などのコマンドと、本を直接開く場合とで、使うプログラムが違います。

```powershell
& "$env:LOCALAPPDATA\Programs\comieye\resources\comieye\comieye.exe" serve
& "$env:LOCALAPPDATA\Programs\comieye\comieye.exe" 本のファイル
```

アンインストールは、Windows の設定にある「インストールされているアプリ」から行います。
設定と履歴は `%APPDATA%\comieye` と `%LOCALAPPDATA%\comieye` に残ります。不要なら、これらのフォルダを削除してください。

## 使い方

1. `comieye` を起動し、「設定」で本のフォルダを追加します。
2. 本をクリックすると読み始めます。`comieye 本のファイル` で直接開くこともできます。

最初の取り込みには時間がかかります。`comieye scan --print-estimate フォルダ` で所要時間の目安が分かります。このコマンドは何も保存しません。

画面は、システムやブラウザの言語に合わせて、日本語、英語、中国語（簡体字・繁体字）、韓国語、スペイン語、ドイツ語、フランス語で表示します。それ以外の言語では英語になります。デスクトップのウィンドウでは「設定」でも選べます。コマンドの出力と以下の文書は英語です。

- スマートフォンやタブレットで読む：[Reading in a web browser](docs/web.md)
- 設定の一覧：[Settings](docs/settings.md)
- できないこと、制限事項：[Decisions and limits](docs/decisions.md)

### 閲覧中のキー

初期設定は次のとおりです。ライブラリ画面の「設定」で変更できます。

| キー | 動作 |
|---|---|
| Space、Shift+Space | ページ内の次（前）の部分へ移動し、端まで来たらページをめくる。長押しで高速ページ送り |
| ← → | 読む方向に合わせてページをめくる |
| Page Up、Page Down、Home、End | 前、次、最初、最後のページ |
| ↑ ↓、マウスホイール | スクロール |
| `b`, `w`, `h`, `n` | ページ全体、幅に合わせる、高さに合わせる、原寸 |
| `u` | 拡大表示の許可 |
| `s`、`x` | 見開き表示の切り替え、見開きの組み合わせを 1 ページずらす |
| `d` | 読む方向の切り替え |
| `r` | ページを右に回転（本を閉じるまで有効） |
| `a`、`o` | 画像補正、この本のその他の設定 |
| F11, `f` | 閲覧中の全画面表示の切り替え（ツールバーのボタンでも可）。Mac では通常 F11 がデスクトップの表示に使われるため、`f` を使用 |
| Esc | 全画面表示を終了。もう一度押すとライブラリに戻る |

## ビルド

Rust 1.100、Node.js 22.18 以降、C コンパイラが必要です。初回のビルドでは、PDFium ライブラリと Electron をダウンロードします。

```sh
./build.sh          # 全体をビルド
./run.sh            # ウィンドウを起動。./run.sh 本のファイル で直接開く
./run.sh serve      # comieye の他のコマンドも同じ形で実行
./trial.sh          # 自動生成した本で試す。自分の本や設定には影響しない
./check.sh          # 速度以外のすべてのチェック。./check.sh lint で一部だけ実行
```

Apple silicon の Mac でもこれらのコマンドが使えます。
`./package.sh` で作成される `.dmg` には、Apple に登録された開発者の署名がありません。そのため、ダウンロードした Mac では最初に起動を止められます。
リリース用の署名は、GitHub Actions が `contrib/package/sign-macos.sh` で行います。

x86-64 の Windows では、Visual Studio の C++ ビルドツールを入れて、Git Bash で実行します。
`./package.sh` でインストーラーを作成します。

`./package.sh` で `target/packages` にパッケージを作成します。Linux での動作には、ビルドした環境と同じかそれ以降の glibc が必要です。
`contrib/package/build.sh` を使うと、Debian 12 のコンテナ内で作成します。podman が必要です。

リリースするには、`Cargo.toml` のバージョンを変え、`cargo check` で `Cargo.lock` を更新して、両方をコミットします。そのあと同じバージョンのタグ（例：`v0.1.0`）を push すると、GitHub Actions がチェックを実行し、パッケージを作成して公開します。
`v0.3.0-rc1` のようにハイフンを含むバージョンはテスト版になります。

仕組みや設計の理由は [Design](docs/design.md) と [Decisions and limits](docs/decisions.md) にあります。
セキュリティ上の問題は、[SECURITY.md](SECURITY.md) の手順で報告してください。

## ライセンス

[Apache License 2.0](LICENSE-APACHE) と [MIT License](LICENSE-MIT) のどちらかを選んで利用できます。
パッケージには他のソフトウェアも含まれます。それらのライセンスは、パッケージ内の `resources/licences`（macOS では `Contents/Resources`）にあります。

特に明示しない限り、comieye への収録を意図して提出されたコントリビューション（Apache License 2.0 の定義による）は、追加条件なしで両方のライセンスのもとで提供されるものとします。
