# CLI の使い方

```text
pdf-stamp --help
pdf-stamp apply --help
pdf-stamp fonts
pdf-stamp --version
```

`fonts` に表示される PostScript 名を `--font` に指定します。`fonts --all` は利用できない理由も表示し、`fonts --json` は全件を JSON で出力します。

```sh
pdf-stamp apply "入力.pdf" -o "出力.pdf" --text "社外秘" --font HiraginoSans-W6 --size 80% --color '#FF0000' --opacity 10 --rotation -30 --offset-x -0.5 --owner-password-file password.txt
```

Windows では例の `HiraginoSans-W6` を `YuGothic-Bold` に置き換えて PowerShell で実行できます。実際に利用可能なフォント名は `pdf-stamp fonts` で確認してください。サイズは `80%` のような整数の相対指定か、`48pt` のような絶対指定です。`--rotation -30` または `--offset-x -0.5` のように負の小数には先頭のゼロを付け、負の指数を使う場合は `--rotation=-1e-2` と書きます。透かし文字列がハイフンで始まる場合は `--text=-DRAFT-` と書きます。

## 権限パスワード

- `--owner-password-file` には、権限パスワードだけを書いた UTF-8 ファイルを指定します。末尾の改行は1つまで除かれます。ファイルを他の人から読み取れない場所とアクセス権で管理してください。
- 環境変数 `PDF_STAMP_OWNER_PASSWORD` でも指定できます。処理後は環境変数を削除してください。引数またはファイルで指定すると、環境変数より優先されます。
- `--owner-password="$password"` の形で変数を引数として渡すこともできます。引数の値はシェルの履歴やプロセス一覧から見えることがあります。共用環境ではファイルまたは環境変数を使い、`--owner-password` と `--owner-password-file` は同時に指定しないでください。

## フォルダ内の PDF を一括処理する

親フォルダは処理前に作成します。成功時の `apply` は標準出力に何も表示しません。終了コードは成功が 0、処理エラーが 1、引数の誤りが 2 です。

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

同名の出力を置き換える場合だけ `--overwrite` を指定します。入力ファイル自体に書き戻すことはできません。
