# Mikura Video Library

手元のフォルダにある動画を一覧にし、情報を見て、そのまま再生できる 超軽量・超シンプルなWindows 用のデスクトップアプリです

A Windows desktop app to browse, inspect and play the videos in your local folders. Built with Rust (Tauri 2) and WebView2.

![一覧画面](docs/screenshots/library.webp)

## 特徴

- 複数のフォルダ（サブフォルダを含む）の動画を、サムネイル付きのグリッドかリストで一覧できる
- 長さ・解像度・コーデック・ビットレートなどの動画情報を表示する。読み込んだ情報は SQLite に保存し、2 回目以降の起動では変更のあったファイルだけを読み直す
- アプリ内のプレイヤーで再生し、← / → キーで設定した秒数（1〜15 秒、既定は 5 秒）だけ戻る・進む
- 再生速度を 0.1〜2.0 倍の範囲で、0.1 刻みで変えられる。1 本をくり返すリピート再生もできる
- MKV・AVI・MOV・WMV などの WebView2 で直接再生できない動画は、初回の再生時に MP4 へ変換してキャッシュする。映像が H.264 なら映像はそのまま使い、音声だけを AAC に変換する
- HEVC の動画は、起動時に WebView2 が再生できるかを調べ、できればそのまま再生する。できない環境では H.264 に変換する
- 続きから再生、ファイル名やパスでの検索、並べ替え、お気に入り、タグ
- 動画はアプリ内の `127.0.0.1` のサーバーからランダムなトークン付きで配信し、外部には送信しない
- 新しいバージョンが公開されているかを GitHub で確認し、あればリリースページをブラウザで開ける

## 動作環境

- Windows 10 / 11（64 ビット）
- Microsoft Edge WebView2 ランタイム（Windows 11 には標準で入っている）

## インストール

zip 版とインストーラ版があります。どちらも [Releases](https://github.com/seisinw/mikura-video-library/releases) からダウンロードできます。

### zip 版

1. `MikuraVideoLibrary-<版>-win-x64.zip` を好きなフォルダに展開する
2. `mikura-video-library.exe` をダブルクリックして起動する

`ffmpeg.exe` と `ffprobe.exe` は、`mikura-video-library.exe` と同じフォルダに置いたままにしてください。動画情報の読み込み、サムネイルの作成、変換に使います。

zip に入っているファイルは次のとおりです。

| ファイル | 内容 |
| --- | --- |
| `mikura-video-library.exe` | アプリ本体 |
| `ffmpeg.exe` / `ffprobe.exe` | 動画情報の読み込み・サムネイル・変換に使う（GPL ビルド） |
| `FFMPEG-LICENSE.txt` | ffmpeg のライセンス |
| `LICENSE` | このアプリのライセンス（MIT） |
| `README.md` | この説明書 |

### インストーラ版

`Mikura Video Library_<版>_x64-setup.exe` を実行します。インストール後はスタートメニューから起動できます。

## 使い方

1. 左下の「設定」を開き、「＋ フォルダを追加」で動画のフォルダを選ぶ（複数選べる）
2. 一覧の動画をクリックすると、右側に動画情報が出る
3. 動画をダブルクリックするか、「▶ 再生」を押して再生する

初回の起動時は、動画フォルダが登録されていない状態で始まります。フォルダを追加すると、すぐに読み込みが始まります。

動画を選ぶと、右側に長さ・解像度・コーデックなどの情報が出ます。

![動画情報パネル](docs/screenshots/detail.webp)

再生画面では、← / → キーかボタンで、設定した秒数だけ戻ったり進んだりできます。

![プレイヤー](docs/screenshots/player.png)

### キー操作

プレイヤー

| キー | 動作 |
| --- | --- |
| ← / → | 設定した秒数だけ戻る／進む |
| Space / K | 再生・一時停止 |
| ↑ / ↓ | 音量 |
| M | ミュート |
| F / ダブルクリック | 全画面 |
| Home | 先頭へ |
| `[` / `]` | 再生速度を 0.1 下げる／上げる（0.1〜2.0 倍） |
| `\`（日本語キーボードでは `¥` も可） | 再生速度を 1.0 倍に戻す |
| R | リピート再生のオン／オフ |
| Esc | 全画面を解除／一覧へ戻る |

再生速度は、操作バーの「1.0x」ボタンからも選べます。選んだ速度は別の動画に切り替えても引き継ぎ、アプリを終了すると 1.0 倍に戻ります。

リピート再生をオンにすると、最後まで再生したら先頭に戻って再生を続けます。操作バーの「🔁」ボタンでも切り替えられます。動画を開くたびにオフから始まります。

一覧

| キー | 動作 |
| --- | --- |
| ← → ↑ ↓ | 選択を移動 |
| Enter | 再生（途中まで見た動画は続きから） |
| Esc | 右の動画情報パネルを閉じる（パネルの × でも閉じる） |
| Delete | 選択中の動画ファイルをごみ箱に移動する（確認あり） |

ごみ箱に入れられないファイル（ごみ箱の容量を超える大きさのファイル、ネットワーク上のファイルなど）は削除せず、エラーを表示します。見つからなくなった動画で Delete を押すと、一覧から外すだけです。

一覧の並べ替え（項目と昇順・降順）と、グリッドかリストかの表示形式は保存され、次に起動したときも同じ状態で始まります。

### 設定できること

| 項目 | 内容 |
| --- | --- |
| 動画フォルダ | 追加・削除・有効と無効の切り替え（無効にすると一覧に出なくなる） |
| ← → キーの秒数 | 1〜15 秒（既定は 5 秒） |
| 変換キャッシュ | 保存先と上限（既定は 40GB。超えたら古く使ったものから削除） |
| ffmpeg のフォルダ | 空欄なら同梱の ffmpeg を使う |
| アプリの更新 | 「更新を確認」で最新のリリースを確認する。起動時に自動で確認するかどうか（既定はオン） |

![設定画面](docs/screenshots/settings.png)

### 更新の確認

起動したとき（設定でオフにできる）と、設定画面の「更新を確認」を押したときに、GitHub に公開されている最新のリリースを確認します。新しいバージョンがあれば、一覧画面にお知らせが出て、「リリースページを開く」で既定のブラウザにリリースページを開きます。

確認のときに通信するのは GitHub の API（`api.github.com`）だけで、送るのは「最新のリリースを教えて」という問い合わせです。動画やフォルダの情報は送りません。アプリが自分で更新を入れ替えることはないので、新しい版はリリースページから入手してください。

## データの保存先

データの保存先は、次の順で決まります。

1. 環境変数 `MIKURA_DATA_DIR` を指定したときは、そのフォルダ
2. 指定がなければ `%APPDATA%\mikura-video-library\`（通常はここ）
3. AppData に書き込めない環境では、exe と同じフォルダの `data\`

保存先の中身は次のとおりです。

| ファイル・フォルダ | 内容 |
| --- | --- |
| `library.db` | SQLite のデータベース（フォルダ・動画情報・タグ・再生位置・設定） |
| `thumbs\` | サムネイル |
| `transcodes\` | 変換キャッシュ（設定で保存先を変えられる） |
| `webview\` | 画面の表示データ。一覧の並べ替え・表示形式と音量もここに入る（保存先が 1 か 3 のとき。2 のときは `%LOCALAPPDATA%\com.mikura.videolibrary\`） |

保存先のフォルダを消すと、一覧・タグ・お気に入り・再生位置・設定が初期状態に戻ります。動画ファイル自体は消えません。

旧名（Video Library）の頃のデータ `%APPDATA%\video-library\` がある場合は、初回の起動時に `%APPDATA%\mikura-video-library\` へ移して引き継ぎます。

## アンインストール

- zip 版: 展開したフォルダと、データの保存先のフォルダを削除する
- インストーラ版: Windows の「設定」→「アプリ」から削除する。データの保存先のフォルダも、不要なら削除する

## 制限事項

- Windows 専用です
- 字幕は表示しません（変換時に字幕は取り除かれます）
- MKV などは、初回の再生時に変換を待つ時間があります。映像が H.264 でない動画（Xvid の AVI、ProRes の MOV、WMV、MPEG-2 など）は映像も変換するため、長い動画では数分〜十数分かかります
- インターレースの動画（MPEG-2 の放送録画など）は、変換時にインターレースを解除しないため、横縞が出ることがあります
- HEVC をそのまま再生できるかは、PC の環境によって変わります

## 対応している形式

一覧に出す拡張子は次のとおりです（大文字・小文字は区別しません）。

`mp4` `m4v` `mkv` `webm` `mov` `avi` `wmv` `ts` `m2ts` `mts` `flv` `mpg` `mpeg` `vob` `3gp` `ogv`

このうち、そのまま再生するのは「mp4・m4v で、映像が H.264（再生できる PC では HEVC も）、音声が AAC・MP3・なし」のものだけです。それ以外は、初回の再生時に MP4（H.264 ＋ AAC）へ変換します。

## ソースからビルドする

### 必要なもの

- Rust（stable、MSVC ツールチェーン）と Visual Studio Build Tools の C++ ツール
- Node.js
- WebView2 ランタイム
- `ffmpeg.exe` と `ffprobe.exe`

ffmpeg はリポジトリに含めていません。ビルドやテストの前に、`src-tauri\binaries\` に `ffmpeg.exe` と `ffprobe.exe` を置いてください。ここに置いたものがアプリに同梱されます。置いていないと、`cargo test` を含むすべてのビルドが「resource path `binaries\ffmpeg.exe` doesn't exist」で失敗します。

たとえば `winget install Gyan.FFmpeg.Essentials` で入れたものの `bin\ffmpeg.exe` と `bin\ffprobe.exe` をコピーします。

### コマンド

```powershell
npm install
.\dev.ps1                    # 開発用に起動する（データは .devdata\ に保存）
npm run tauri build          # src-tauri\target\release\ に exe とインストーラを作る
cd src-tauri; cargo test     # Rust のテストを実行する
```

`dev.ps1` は、環境変数 `MIKURA_DATA_DIR` をプロジェクト内の `.devdata\` に向けてから `npm run tauri dev` を実行します。

### 配布用の zip を作る

```powershell
npm run tauri build
.\make-release.ps1           # release\MikuraVideoLibrary-<版>-win-x64.zip を作る
```

## 技術スタック

| 部分 | 使っているもの |
| --- | --- |
| アプリのフレームワーク | Tauri 2（Rust）、WebView2 |
| 画面 | Svelte 5、Vite |
| データベース | SQLite（rusqlite） |
| 動画の配信 | axum、tower-http（Range リクエストに対応） |
| 動画情報・サムネイル・変換 | ffmpeg / ffprobe |
| 更新の確認 | ureq（Windows 標準の TLS を使用）、tauri-plugin-opener |

## ディレクトリ構成

```
src/                    Svelte の画面
  App.svelte            画面の切り替えとイベントの受け取り
  Library.svelte        一覧と動画情報パネル
  Player.svelte         プレイヤーとキー操作
  Settings.svelte       設定画面
  lib/api.ts            Rust 側のコマンドの呼び出し
src-tauri/src/
  main.rs               起動、データの保存先の決定、ウィンドウの作成
  scanner.rs            フォルダの走査と、データベースとの差分（新規・変更・消失・移動）
  probe.rs              ffprobe の結果の解析
  transcode.rs          直接再生できるかの判定、変換、キャッシュの管理
  thumbs.rs             サムネイルの作成
  server.rs             127.0.0.1 での動画の配信
  db.rs                 スキーマとクエリ
  commands.rs           画面から呼ぶコマンド
dev.ps1                 開発用の起動スクリプト
make-release.ps1        配布用 zip の作成スクリプト
```

## ライセンス

このアプリのソースコードは [MIT License](LICENSE) で公開しています。

配布用の zip とインストーラに同梱している ffmpeg / ffprobe は、このライセンスの対象外です。これらは GPL ライセンスのビルドで、ライセンスの全文は `FFMPEG-LICENSE.txt` にあります。

スクリーンショットに映っている映像は「Big Buck Bunny」です。© 2008 Blender Foundation / [www.bigbuckbunny.org](https://www.bigbuckbunny.org/)、[CC BY 3.0](https://creativecommons.org/licenses/by/3.0/) のもとで使っています。
