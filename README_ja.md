# voicepeak-cli

**Japanese | [English](README.md)**

プリセット管理と自動音声再生機能を備えた、VOICEPEAK音声合成ソフトウェア用のコマンドラインインターフェースラッパーです。

## 本家のvoicepeakコマンドとの違いは？

このラッパーは、元のVOICEPEAK CLIをいくつかの強力な機能で拡張します：

- 🎵 **mpvによる自動再生** - 出力ファイルが指定されていない場合、生成された音声を自動再生
- 📝 **音声プリセット** - ナレーター、感情、ピッチ設定の組み合わせを保存・再利用
- ⚡ **すぐに再生** - VOICEPEAKが書き出している途中の音声をmpvに流すので、起動から約0.6〜0.8秒で再生が始まる
- 📜 **長文対応** - 140文字を超えるテキストを文の区切りで分割し、途切れずに再生
- 🧾 **順番どおりの再生** - `--queue`で他の再生の終了を待ち、呼び出し順に再生
- 🛡️ **VOICEPEAKの失敗への対策** - ランダムに起きるクラッシュを再試行し、音声を書き出した後に終了しない状態を検出
- 🔄 **パイプ入力対応** - stdinからテキストを受け取り: `echo "テキスト" | vpsay`
- 🚀 **バックグラウンド実行** - `--bg`で音声生成・再生中にシェルの制御を即座に返す
- 🔇 **クリーンな出力** - デフォルトで技術的な出力を抑制（`--verbose`でデバッグ情報表示）
- ⚙️ **設定ファイル** - `~/.config/vpsay/config.toml`に好みの設定を保存

## 主な利点

- **効率的なワークフロー**: 音声ファイルの手動保存・再生が不要 - 実行するだけで聞ける
- **バッチ処理**: 文字数制限を気にせず長い文書を処理可能
- **柔軟な入力**: 直接テキスト、ファイル、他のコマンドからのパイプ入力に対応
- **パーソナライゼーション**: お気に入りの音声設定を保存して一貫した結果を取得
- **プロフェッショナルな出力**: クリーンなインターフェースと、デバッグ用のオプション詳細モード

## 動作要件

- macOS
- [VOICEPEAK](https://www.ai-j.jp/voicepeak/) が `/Applications/voicepeak.app/` にインストール済み
- [mpv](https://mpv.io/) 音声再生用 (Homebrew経由でインストール: `brew install mpv`)
- ビルドにはRust 1.89以上

## インストール

### crates.io から（推奨）

```bash
cargo install voicepeak-cli
```

### ソースから

1. このリポジトリをクローン
2. ビルドしてインストール:
   ```bash
   cargo install --path .
   ```

## 使用方法

### 基本的な使用方法

```bash
# シンプルなテキスト読み上げ（プリセットまたは --narrator が必要）
vpsay "こんにちは、世界！"

# ナレーターを明示的に指定
vpsay "こんにちは、世界！" --narrator "Natsuki Karin"

# 自動再生ではなくファイルに保存
vpsay "こんにちは、世界！" --narrator "Natsuki Karin" -o output.wav

# ファイルから読み込み
vpsay -t input.txt --narrator "Natsuki Karin"

# パイプ入力
echo "こんにちは、世界！" | vpsay --narrator "Natsuki Karin"
cat document.txt | vpsay -p karin-happy
```

### プリセットの使用

```bash
# 利用可能なプリセットを一覧表示
vpsay --list-presets

# プリセットを使用
vpsay "こんにちは、世界！" -p karin-happy

# プリセット設定を上書き（指定した項目だけが置き換わる）
vpsay "こんにちは、世界！" -p karin-happy --emotion "sasayaki=50"
```

### 音声制御

```bash
# 音声パラメータの制御
vpsay "こんにちは、世界！" --narrator "Natsuki Karin" --speed 120 --pitch 50

# 音量を変更（vpsayが適用。1.0で変化なし）
vpsay "こんにちは、世界！" --volume 0.5

# 利用可能なナレーターの一覧
vpsay --list-narrator

# 特定のナレーターの感情一覧
vpsay --list-emotion "Natsuki Karin"
```

### テキスト長の処理

```bash
# 自動テキスト分割を許可（デフォルト）
vpsay "非常に長いテキスト..."

# 厳格モード: 140文字を超えるテキストを拒否
vpsay "テキスト" --strict-length
```

VOICEPEAKが一度に受け付けるのは140文字までです。それより長いテキストは文単位でまとめて分割し（140文字を超える文は読点や空白で区切ります）、区切った部分の間に0.3秒の無音を入れます。改行も文の区切りとして扱います。VOICEPEAKは改行を無視するため、句点などで終わっていない行には「。」を付けて読み上げます。

### バックグラウンド実行

```bash
# バックグラウンドで実行（即座にシェルに制御を返す）
vpsay --bg "こんにちは、世界！"

# 他のオプションとの組み合わせ
vpsay --bg -p karin-happy "こんにちは、世界！"
vpsay --bg -o output.wav "こんにちは、世界！"
echo "こんにちは" | vpsay --bg

# 重ならないよう呼び出し順に再生
vpsay --bg --queue "ビルドを開始するわよ"
vpsay --bg --queue "ビルドが完了したわよ"
```

### 再生キュー

| 呼び出し方 | 動作 |
|---|---|
| `--queue`なし（デフォルト） | すぐに再生します。他の再生と重なることがあります。 |
| `--queue`あり | 合成はすぐに始めますが、他の再生（`--queue`の有無を問わず）がすべて終わってから再生します。`--queue`同士は呼び出した順に再生されます。 |

`-o`を指定した場合、`--queue`は効果がありません。なお、VOICEPEAKは同時に2つ実行できないため、合成そのものは他の呼び出しの合成が終わるのを待ちます。

## 設定

設定は `~/.config/vpsay/config.toml` に保存されます。ファイルは初回実行時に自動作成されます。

> **v0.8.x 以前からのアップグレード:** Vite+（`vp`）との衝突を避けるため、v0.9.0 でコマンド名を `vp` から `vpsay` に変更しました。旧`~/.config/vp/config.toml`を`~/.config/vpsay/config.toml`に移動してください。

### 設定例

```toml
default_preset = "karin-custom"

[[presets]]
name = "karin-custom"
narrator = "Natsuki Karin"
emotions = [
    { name = "hightension", value = 10 },
    { name = "sasayaki", value = 20 },
]
pitch = 30
speed = 120

[[presets]]
name = "karin-normal"
narrator = "Natsuki Karin"

[[presets]]
name = "karin-happy"
narrator = "Natsuki Karin"
emotions = [{ name = "hightension", value = 50 }]
volume = 0.8
```

### 設定フィールド

- `default_preset`: オプション。`-p`オプションが指定されていない場合に使用するプリセット
- `presets`: 音声プリセットの配列

#### プリセットフィールド

- `name`: 一意のプリセット識別子
- `narrator`: 音声ナレーター名。`vpsay --list-narrator` で表示される名前（例: `Natsuki Karin`）を指定してください。`夏色花梨` のような日本語名を渡すと VOICEPEAK 1.2.23 がクラッシュします
- `emotions`: 任意。`name`と`value`を持つ感情パラメータの配列（`vpsay --list-emotion <NARRATOR>`で確認）
- `speed` / `pitch` / `volume`: 任意。コマンドラインオプションと同じ意味

## コマンドラインオプション

```
使用方法: vpsay [OPTIONS] [TEXT]

引数:
  [TEXT]  読み上げるテキスト（またはstdinからのパイプ）

オプション:
  -t, --text <FILE>              読み上げるテキストファイル
  -o, --out <FILE>               出力するWAVファイルのパス（オプション - 指定しない場合はmpvで再生）
  -n, --narrator <NAME>          音声の名前（--list-narratorで一覧を表示）
  -e, --emotion <EXPR>           感情表現（例: happy=50,sad=50）
  -p, --preset <NAME>            音声プリセットを使用（--list-presetsで一覧を表示）
      --speed <VALUE>            速度（50〜200）
      --pitch <VALUE>            ピッチ（-300〜300）
      --volume <VALUE>           音量の倍率（デフォルト1.0）
      --list-narrator            音声一覧を表示
      --list-emotion <NARRATOR>  指定した音声の感情一覧を表示
      --list-presets             利用可能なプリセットを表示
      --strict-length            140文字を超える入力を分割せずに拒否
      --queue                    他の再生が終わるまで待ち、呼び出し順に再生
      --bg                       バックグラウンドで実行（即座に制御を返す）
  -v, --verbose                  詳細出力を有効化（VOICEPEAKのメッセージと所要時間を表示）
  -h, --help                     ヘルプを表示
  -V, --version                  バージョンを表示
```

## パラメータの優先順位

複数のソースが同じパラメータを指定した場合の優先順位は以下の通りです:

1. コマンドラインオプション（最高優先度）
2. プリセット（`-p`、または`-p`を省略したときは`default_preset`）
3. VOICEPEAKのデフォルト値（最低優先度）

項目ごとに上書きされます。例えば`vpsay "テキスト" -p karin-happy -e "sasayaki=50"`は、プリセットのナレーター、速度、ピッチ、音量のまま、感情だけを置き換えます。`-e`はプリセットの感情をまとめて置き換えます。

## ライセンス

このプロジェクトはMITライセンスの下でライセンスされています。詳細は[LICENSE](LICENSE)ファイルをご覧ください。
VOICEPEAKと生成した音声の利用には、VOICEPEAKの使用許諾契約が適用されます。

## 貢献

貢献を歓迎します！このプロジェクトに貢献する詳細なガイドラインについては、[CONTRIBUTING.md](CONTRIBUTING.md)をご覧ください。
