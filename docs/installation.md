# インストールと初回起動

配布元を確認してから、OS と CPU に合う配布ファイルを使ってください。

## macOS（Apple Silicon、macOS 13 以降）

1. `pdf-stamp-<版>-macos-arm64.zip` を Finder で展開し、`PDF Stamp.app` を「アプリケーション」に移動します。
2. アプリを開きます。開発元の確認に関する警告で止まったら、アプリを開こうとした直後に「システム設定」→「プライバシーとセキュリティ」を開き、PDF Stamp の「このまま開く」を選びます。表示された確認で「開く」を選びます。 [Apple の手順](https://support.apple.com/ja-jp/102445)

更新するときは PDF Stamp と実行中の CLI を終了し、Finder で「アプリケーション」にある `PDF Stamp.app` を新しい版に置き換えます。

CLI はアプリの中にあります。ターミナルから次のように起動します。

```sh
"/Applications/PDF Stamp.app/Contents/MacOS/pdf-stamp" fonts
```

GUI の初回起動を許可しても CLI が隔離属性により止まる場合は、信頼できる ZIP を展開した直後のアプリであることを確認し、対象アプリの隔離属性を取り除いてから再度実行します。

```sh
xattr -dr com.apple.quarantine "/Applications/PDF Stamp.app"
"/Applications/PDF Stamp.app/Contents/MacOS/pdf-stamp" fonts
```

PATH が通っている自分のディレクトリにシンボリックリンクを作ると、`pdf-stamp` だけで起動できます。`~/.local/bin` を使う例です。このディレクトリが PATH に含まれていない場合、末尾の `export` をターミナルで実行し、以降も使う場合は zsh の `~/.zshrc` に追記します。

```sh
mkdir -p "$HOME/.local/bin"
ln -s "/Applications/PDF Stamp.app/Contents/MacOS/pdf-stamp" "$HOME/.local/bin/pdf-stamp"
export PATH="$HOME/.local/bin:$PATH"
pdf-stamp fonts
```

アンインストールするには、アプリを終了して `PDF Stamp.app` をゴミ箱に移します。作成したシンボリックリンクも不要であれば削除します。

## Windows 11（x64）

- `pdf-stamp-<版>-windows-x64-user-setup.exe` は現在の利用者用です。管理者権限は不要です。既定のインストール先は `%LOCALAPPDATA%\Programs\PDF Stamp` です。
- `pdf-stamp-<版>-windows-x64-system-setup.exe` は全利用者用です。管理者権限が必要です。既定のインストール先は `%ProgramFiles%\PDF Stamp` です。変更する場合は、一般の利用者が書き込めるフォルダを避けてください。

1. インストーラーを開きます。SmartScreen に警告が出た場合、信頼できる配布元から取得したファイルであることを確認し、「詳細情報」→「実行」を選びます。実行を許可する項目が出ない管理対象 PC では管理者に確認してください。 [Microsoft の SmartScreen の説明](https://support.microsoft.com/en-us/windows/security/windows-security/app-browser-control-in-the-windows-security-app)
2. インストール先を確認し、必要に応じて変更します。「PATH に追加する」は既定でオンです。
3. スタートメニューの「PDF Stamp」から起動します。PATH に追加した場合はコマンドプロンプトや Windows Terminal を開き直し、`pdf-stamp fonts` を実行して確認します。PATH に追加しなかった場合は、インストール先の `bin\pdf-stamp.exe` をフルパスで実行します。

同じ範囲で更新するには、アプリと CLI を閉じ、既存のインストール先に同じ種類のインストーラーを実行します。場所を変える場合は先に「設定」→「アプリ」→「インストールされているアプリ」で PDF Stamp をアンインストールしてください。両方の範囲にインストールしている場合、コマンド名だけで起動すると PATH で先に見つかる版が使われます。`where.exe pdf-stamp` で双方のパスを確認できます。

更新が途中で失敗したら、アプリや CLI を閉じ、インストーラーを再実行して完了させます。サイレント更新が失敗した場合は通常どおり画面を開いて再実行し、表示される衝突を確認します。ジャンクションやシンボリックリンクが表示された場合はリンクの参照先を確認し、表示された項目のリンクだけを取り除いてから再実行します。

管理者向けのサイレント指定は `/S` です。初回のみ `/D=C:\任意のフォルダ\PDF Stamp` を末尾に指定してインストール先を変更できます。`/D=` の値は空白を含んでも引用符で囲みません。サイレントの場合も PATH 追加は既定で有効です。
