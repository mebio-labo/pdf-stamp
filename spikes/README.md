# PDF Stamp の技術検証

macOS の検証用コードです。独立した Cargo ワークスペースで実行します。リポジトリのルートから次のコマンドを実行すると、qpdf の組み込みビルド、PDF の合成と暗号化、hayro の描画結果を確認できます。

```sh
work_dir=$(mktemp -d)
python3 spikes/fixtures.py "$work_dir/pdf"
cargo run --locked --manifest-path spikes/Cargo.toml -- "$work_dir/pdf"
```

`r6-copy.pdf` と `r6-no-copy.pdf` は、コピーの権限だけが異なる検証 PDF です。Acrobat でセキュリティの詳細を確認し、本文をコピーしてページ抽出を試します。`overlay.pdf` は、元の2ページに同じ透かしを重ねた PDF です。`geometry-*.png` と `geometry-scaled-*.png` で、CropBox、回転、UserUnit の検証結果を比較できます。

## 証明書暗号化とカラー字形の検証

証明書暗号化の検証には JDK と Apache PDFBox 3.0.6 の `pdfbox-app-3.0.6.jar`、カラー字形の検証には Python の `fonttools` が必要です。`pdfbox_jar` に JAR の絶対パスを指定します。証明書と一時鍵は検証中に生成します。 [Apache PDFBox 3.0.6](https://pdfbox.apache.org/3.0/download.html)

```sh
keytool -genkeypair -keystore "$work_dir/fixture.p12" -storetype PKCS12 \
  -storepass fixture-only -alias pdfstamp -keyalg RSA -keysize 2048 \
  -dname 'CN=PDF Stamp test fixture' -validity 7 -noprompt
java -cp "$pdfbox_jar" spikes/CertificateFixture.java \
  "$work_dir/pdf/input.pdf" "$work_dir/pdf/certificate.pdf" "$work_dir/fixture.p12"
python3 spikes/mixed_font.py "$work_dir/mixed.ttf"
cargo run --locked --manifest-path spikes/Cargo.toml -- \
  "$work_dir/pdf" "$work_dir/pdf/certificate.pdf" "$work_dir/mixed.ttf"
```

## ファイルシステムの検証

調べるボリューム上に空の検証用ディレクトリを作ります。次の例では現在の一時ディレクトリと同じボリュームを調べます。

```sh
probe_dir=$(mktemp -d "$work_dir/fs.XXXXXX")
chmod +a 'everyone allow read,file_inherit' "$probe_dir"
cargo run --locked --manifest-path spikes/Cargo.toml -- --filesystem "$probe_dir"
ls -le "$probe_dir"
```

## Windows の日本語フォントと保存ダイアログ

Windows x64 で `scripts/build-windows.ps1` を実行してから、Python でフォントの埋め込み権限を確認します。OS/2 テーブルの値はインストール済みフォントのファイルを読み取り、フォント一覧の結果と並べて表示します。

```powershell
python spikes/windows_fonts.py build/windows/bin/pdf-stamp.exe
```

保存ダイアログは `build/windows/PdfStamp.exe` から確認します。入力 PDF を開いて透かし文字列・フォント・権限パスワードを入力し、「実行…」を押します。

1. 入力と同じフォルダと `<入力名>_stamped.pdf` が示されることを確認します。
2. 保存を一度キャンセルします。透かし文字列を空にし、空の検証用フォルダに新しい名前で保存します。設定エラーが出て、その名前の空ファイルが作られていないことを確認します。その後、透かし文字列を戻して保存し、出力された PDF を確認します。
3. 同じ名前を選ぶと Windows の置き換え確認が出ます。キャンセルすると元の出力が残り、承諾すると置き換わります。
4. 入力 PDF と同じパスを選んで承諾すると、入力を上書きせずにアプリがエラーを表示します。
