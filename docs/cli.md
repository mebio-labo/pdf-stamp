# CLI の使い方（PDF Stamp）

`apply` は PDF 1件に透かしを付けて保護します。`fonts` は透かしに使うフォントの一覧を表示します。ターミナルで `pdf-stamp` が見つからない場合は、CLI の起動方法を確認してください。 [インストールと初回起動](installation.md)

## `apply` で PDF を処理する

```sh
pdf-stamp apply "入力.pdf" -o "出力.pdf" --text "社外秘" --font HiraginoSans-W6 --owner-password-file password.txt
```

この例では、事前に `password.txt` に権限パスワードを保存しておきます。Windows の PowerShell でも同じ書き方で実行できます。たとえば、利用可能なら Windows では `HiraginoSans-W6` の代わりに `YuGothic-Bold` を指定できます。実際のフォント名は `pdf-stamp fonts` の先頭列で確認してください。

### 必須引数

| 引数 | 内容 |
|---|---|
| `<INPUT>` | `apply` に渡す入力 PDF のパス |
| `-o <OUTPUT>` または `--output <OUTPUT>` | 出力 PDF のパス。親フォルダは事前に作ります。入力と同じファイルには書き出せません |
| `--text <TEXT>` | 透かしにする1行の文字列。1〜200文字で、改行やタブを含めず、空白だけの指定はできません |
| `--font <POSTSCRIPT_NAME>` | 透かしに使うフォントの PostScript 名 |

この4項目に加え、[権限パスワード](#権限パスワード)の指定が必要です。

### オプションと省略時の動作

| オプション | 指定できる値・動作 | 省略した場合 |
|---|---|---|
| `--size <SIZE>` | `1%`〜`100%` の整数の割合、または `1pt`〜`500pt` のポイント数。例は `80%`、`48pt` | `100%` |
| `--color <#RRGGBB>` | 16進数6桁の RGB 色。例は `'#FF0000'` | 黒（`#000000`） |
| `--opacity <PERCENT>` | 1〜100 の整数。不透明度100%で完全に不透明 | 3% |
| `--rotation <DEG>` | −180〜180 度。表示上の反時計回りが正 | 反時計回りに55度 |
| `--position <POSITION>` | 下表の9か所から選択 | 中央（`center`） |
| `--offset-x <MM>` | −500〜500 mm。指定した配置位置から横にずらします。右が正 | 0 mm |
| `--offset-y <MM>` | −500〜500 mm。指定した配置位置から縦にずらします。上が正 | 0 mm |
| `--overwrite` | 既存の出力ファイルの置き換えを許可するフラグ。値は付けません | 出力先に同名ファイルがあれば `OUTPUT_EXISTS` で終了します |

`--size` の100%は、指定した角度の透かしがページ内に収まる最大の大きさです。割合を指定した場合はページごとに計算します。ポイントを指定した場合は、全ページで同じ文字サイズを使います。

| 配置位置 | 左 | 中央 | 右 |
|---|---|---|---|
| 上 | `top-left` | `top-center` | `top-right` |
| 中 | `middle-left` | `center` | `middle-right` |
| 下 | `bottom-left` | `bottom-center` | `bottom-right` |

負の値は `--rotation -30`、`--offset-x -0.5` のように指定します。負の数を指数表記で渡すときは `--rotation=-1e-2` と書きます。透かし文字列がハイフンで始まる場合は `--text=-DRAFT-` と書きます。色の値と、空白を含むパスや文字列は引用符で囲みます。

```sh
pdf-stamp apply "入力.pdf" -o "出力.pdf" --text "社外秘" --font HiraginoSans-W6 --size 80% --color '#FF0000' --opacity 10 --rotation -30 --offset-x -0.5 --owner-password-file password.txt
```

## 権限パスワード

権限パスワードは半角英数字・記号・スペースを使った1〜127文字です。次のいずれかの方法で指定します。

| 指定方法 | 動作 |
|---|---|
| `--owner-password <PASSWORD>` | 引数の値を使います。シェル変数から渡すときは `--owner-password="$password"` と書けます |
| `--owner-password-file <PATH>` | 指定した UTF-8 ファイルの内容を使います。末尾に LF または CRLF があれば、改行を1つ取り除きます |
| 環境変数 `PDF_STAMP_OWNER_PASSWORD` | 2つのオプションを省略したときに使います |

`--owner-password` と `--owner-password-file` を同時に指定するとエラーになります。いずれの方法でも指定しなかった場合は、`PASSWORD_NOT_SPECIFIED` で終了します。引数の値はシェルの履歴やプロセス一覧から見えることがあります。共用環境ではファイルまたは環境変数を使い、パスワードファイルは他の人から読み取れないよう管理してください。処理後は環境変数を削除してください。

## `fonts` でフォントを調べる

```text
pdf-stamp fonts [--all] [--json]
```

オプションを省略すると、埋め込み可能なフォントを1行ずつ表示します。列は PostScript 名、フルネーム、ファミリー名、ウェイトの順で、タブ区切りです。

| オプション | 動作 |
|---|---|
| `--all` | 埋め込みできないフォントも表示し、理由の列を追加します |
| `--json` | 利用可否と理由を含む全フォントを JSON で表示します。`--all` は省略できます |

## ヘルプ・バージョン・終了コード

```text
pdf-stamp --help
pdf-stamp apply --help
pdf-stamp fonts --help
pdf-stamp --version
```

トップの `pdf-stamp --help` には、`apply` と `fonts` の詳細も表示されます。`--help` は `-h`、`--version` は `-V` でも指定できます。成功時の `apply` は標準出力に何も表示しません。`fonts` の一覧とヘルプ・バージョンは標準出力に、エラーと警告は標準エラー出力に表示します。

| 終了コード | 意味 |
|---|---|
| `0` | 成功 |
| `1` | ファイルの入出力、PDF の処理、共通ライブラリの読み込みなどに失敗 |
| `2` | 引数・設定・権限パスワードの指定に問題がある |

## フォルダ内の PDF を一括処理する

### macOS の zsh

```sh
read -rs 'PDF_STAMP_OWNER_PASSWORD?権限パスワード: '
echo
export PDF_STAMP_OWNER_PASSWORD
mkdir -p stamped
for pdf in *.pdf(N); do
  pdf-stamp apply "./$pdf" -o "stamped/$pdf" --text "社外秘" --font HiraginoSans-W6 ||
    echo "失敗: $pdf" >&2
done
unset PDF_STAMP_OWNER_PASSWORD
```

### Windows の PowerShell

```powershell
$secret = Read-Host '権限パスワード' -AsSecureString
$env:PDF_STAMP_OWNER_PASSWORD = [System.Net.NetworkCredential]::new('', $secret).Password
try {
    New-Item -ItemType Directory -Force stamped | Out-Null
    Get-ChildItem -File -Filter *.pdf | ForEach-Object {
        pdf-stamp apply $_.FullName -o (Join-Path stamped $_.Name) --text "社外秘" --font YuGothic-Bold
        if ($LASTEXITCODE -ne 0) { Write-Warning "失敗: $_" }
    }
}
finally {
    Remove-Item Env:PDF_STAMP_OWNER_PASSWORD -ErrorAction SilentlyContinue
    $secret.Dispose()
}
```
