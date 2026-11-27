# テスト用フォント

`PdfStampTestJP-Regular.ttf` は Noto Sans JP をウェイト400で静的化し、テストに使う文字だけに絞って改名したフォントです。英数字、日本語の試験文字、結合アクセント、空白、「■」を含みます。「■」は輪郭が長方形で、`I` と組み合わせて回転方向を確認できます。元フォントとサブセットは SIL Open Font License 1.1 に従います。 [元フォントとライセンス](https://github.com/google/fonts/tree/66a36c8c94b1a5d992ee4e7f392fccfe4945767c/ofl/notosansjp)

リポジトリのルートから再生成します。スクリプトには Python と FontTools 4.69.1 が必要です。

```sh
work_dir=$(mktemp -d)
curl -fL 'https://raw.githubusercontent.com/google/fonts/66a36c8c94b1a5d992ee4e7f392fccfe4945767c/ofl/notosansjp/NotoSansJP%5Bwght%5D.ttf' \
  -o "$work_dir/NotoSansJP.ttf"
python3 tests/fixtures/fonts/subset_font.py "$work_dir/NotoSansJP.ttf" \
  tests/fixtures/fonts/PdfStampTestJP-Regular.ttf
```

| ファイル | SHA-256 |
|---|---|
| 元の Noto Sans JP | `c2f3b4d463500a2ddcd3849cded1fceeb9fd6d1c32e6cbecd568453ba50fc68f` |
| `PdfStampTestJP-Regular.ttf` | `b706219a6b43f69c4f9899ebb6c046d28baf65bdeb907b7fb17b39d0bfc0e5ef` |
