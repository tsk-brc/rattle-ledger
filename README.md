# Rattle家計簿

Anthropicのプログラミング言語[Rattle](https://github.com/anthropics/rattle)で書いた、複式簿記の家計簿Webアプリです。
サーバー(HTTP・JSON・帳簿・保存)はすべてRattleで書いています。画面はサーバーが配信するHTML/CSS/JavaScriptです。
サーバーはRattleのRust方言で書き、証明つきでビルドしています。コードを変えてビルドすると、メモリ安全性(未定義動作が無いこと)の証明も検査し直されます。
ただし、証明の対象はコンパイラの中間表現(MIR)からの実行ファイルで、ソースからMIRへの変換は信頼しています。スタックやヒープを使い切ったときにプロセスが止まることもあります。

- 支出・収入・振替は、金額と科目を選ぶだけで入力できます。複数行の仕訳(複合仕訳)も入力できます。
- 借方と貸方の合計が一致しない仕訳は、サーバーが受け付けません。
- 記録は追記だけです。取り消しは、元の仕訳を消さずに逆仕訳を足して表します。
- 月ごとの収入・支出・収支、支出の内訳、資産と負債の残高、仕訳帳、残高試算表を表示します。

## 起動

Dockerだけで動きます。

```sh
docker compose up --build -d
```

ブラウザで <http://localhost:8080> を開きます。データは名前付きボリューム`ledger-data`に保存され、コンテナを作り直しても残ります。
認証が無いので、待ち受けは`127.0.0.1`だけにしています。同じネットワークの他の端末からは開けません。

初回は、Rattleのコンパイラのイメージ(ダウンロードは約3.8GB、展開すると約11GB)をGHCRから取得してから、アプリをビルドします。
アプリのコードを変えたときのビルドは、数分で終わります。

### Rattleのコンパイラのイメージ

Rattleには配布バイナリが無いため、コンパイラをソースからビルドし(`toolchain/Dockerfile`)、[`ghcr.io/tsk-brc/rattle-toolchain`](https://github.com/tsk-brc/rattle-ledger/pkgs/container/rattle-toolchain)に置いています。
証明を検査済みの標準ライブラリも入っているので、アプリのビルドでは標準ライブラリの検査をやり直しません。

- **x86-64のLinuxでしか動きません。** Apple Siliconでは、Docker DesktopがRosetta経由でamd64として動かします。
- タグはRattleのコミットです。

#### Rattleを更新するとき

コンパイラを手元でビルドして、GHCRにpushします。

1. `toolchain/Dockerfile`の`RATTLE_COMMIT`と、`compose.yaml`にある2か所のタグを、新しいコミットにそろえます。
   Rattleのコミットを変えずに`toolchain/Dockerfile`だけを変えたときも、タグは変えます(例: 末尾に`-2`を付ける)。同じタグを上書きすると、取得済みの環境と中身が食い違います。
2. `docker compose build toolchain`でビルドします。
   - **公式の目安は、12コア・メモリ32GiBで4〜6時間です。** Apple Silicon(8コア、Docker Desktopにメモリ16GiB・スワップ4GiB)では、約9時間半かかりました。
   - 途中で17GBのメモリを使う段階があるため、Docker Desktopのメモリとスワップの合計を18GiB以上にしてください。足りないときは、その段階の手前でエラーにして止めます。
   - ステージごとにキャッシュされるので、途中で止めても、次は終わったステージの続きから始まります。ビルドが終わるまでは、キャッシュを消す`docker builder prune`や`docker system prune`を使わないでください。
3. `write:packages`の権限でGHCRにログインし、`docker compose push toolchain`でpushします。

## 構成

```
crates/
  json/     JSONの解析と出力(数値は整数だけ)
  http/     HTTP/1.1のサーバー、ルーター、静的ファイルの配信
  ledger/   帳簿の決まり: 勘定科目、仕訳の検証、残高の集計。入出力を持たない
  store/    イベントログへの追記と、起動時の読み直し
  server/   上の4つをつなぐ本体(起動、API、初期の科目)
web/        画面(index.html, style.css, app.js)
toolchain/  Rattleのコンパイラをソースからビルドするイメージ(GHCRに置いたものを使う)
```

依存の向きは`server → store → ledger`、`server → http`、`store / server → json`の一方向です。
`ledger`は保存や通信を知らないので、帳簿の決まりだけを単体でテストできます。

### データの保存

変更は、1行1イベントのJSON(`/data/ledger.jsonl`)に追記します。

```json
{"type":"account_opened","id":1,"name":"現金","kind":"asset"}
{"type":"entry_posted","id":1,"date":"2026-12-19","memo":"昼食","lines":[{"account":8,"debit":980,"credit":0},{"account":1,"debit":0,"credit":980}],"reverses":null}
```

- 起動時に先頭から読み直して帳簿を作ります。このとき、新しい入力と同じ検証をもう一度通すので、ログを手で書き換えて貸借が合わなくなっていれば起動を止めます。
- 追記は`fsync`してから応答するので、成功を返した変更は電源が落ちても残ります。書き込み途中で落ちて最後の行が切れていた場合は、その行を捨てて起動します。
- バックアップは、このファイルをコピーするだけです。

## 機能を足すとき

- **新しい集計や画面** (予算、年次レポート、グラフなど): `ledger`に集計の関数を足し、`server/src/api.rs`の`routes`にAPIを1行足します。イベントログから毎回作り直すので、保存形式の移行はいりません。
- **新しい種類の変更** (予算の設定、科目名の変更など): `store`の`Event`に種類を足し、`ledger`に検証の関数を足します。既存のイベントの形は変えずに、新しい`type`として追加します。
- **大きな機能**は、`crates/`に新しいクレートを作り、`server`の`deps`に加えます。クレートの間の依存はBazelのBUILDファイルで宣言するので、意図しない依存はビルドで止まります。

## API

| メソッド | パス                                    | 内容                                                                |
| -------- | --------------------------------------- | ------------------------------------------------------------------- |
| GET      | `/api/health`                           | 死活確認                                                            |
| GET      | `/api/accounts`                         | 科目の一覧(残高つき)                                                |
| POST     | `/api/accounts`                         | 科目の追加 `{"name","kind"}`                                        |
| GET      | `/api/entries?month=YYYY-MM&account=ID` | 仕訳の一覧(日付の新しい順)                                          |
| POST     | `/api/entries`                          | 仕訳の追加 `{"date","memo","lines":[{"account","debit","credit"}]}` |
| POST     | `/api/entries/:id/reverse`              | 逆仕訳で取り消す `{"date"}`                                         |
| GET      | `/api/summary?month=YYYY-MM`            | 月の収入・支出・内訳と、資産・負債の残高                            |
| GET      | `/api/trial-balance`                    | 残高試算表                                                          |

`kind`は`asset`(資産)・`liability`(負債)・`equity`(純資産)・`income`(収益)・`expense`(費用)のどれかです。
金額は円単位の整数で、1行あたり1兆円までです。エラーは`{"error":"..."}`で返します。

## 設定

| 環境変数   | 既定値     | 内容                         |
| ---------- | ---------- | ---------------------------- |
| `PORT`     | `8080`     | 待ち受けるポート             |
| `DATA_DIR` | `/data`    | イベントログを置くフォルダ   |
| `WEB_DIR`  | `/app/web` | 画面のファイルがあるフォルダ |

## テストと静的解析

- 各クレートの`#[test]`は、アプリのイメージをビルドするときに`bazel test`で実行します。テストか証明の検査が失敗すると、イメージはできません。
- Rattleのコードは、Rattle付属のフォーマッターで整形します。`bin/format`で整形し、`bin/format --check`で整形済みかを確かめます。
- 画面(`web/`)はESLintで検査し、Prettierで整形します。Node.jsのバージョンは`.node-version`に合わせてください。

PRとmainへのpushでは、GitHub Actionsで同じ検査が走ります。手元でまとめて流すときは、次のようにします。

```sh
npm ci
bin/ci
```

## 依存の更新(Dependabot)

Dependabotが週1回、次の依存に新しい版が出ていないかを確かめ、PRを作ります。

- 画面の検査に使うnpmのパッケージ(ESLint、Prettierなど)
- GitHub Actionsのアクション
- アプリのイメージのベース(`Dockerfile`のbusybox)

minorとpatchの更新はエコシステムごとに1つのPRにまとまり、npmとGitHub Actionsの分は、`lint`と`test`が通ると自動でマージされます。majorの更新は、手で確かめてからマージします。

- npmのパッケージは、乗っ取られて公開された版を取り込まないよう、公開から7日たった版だけをPRにします。
- Prettierはpatchの更新でも整形が変わることがあるので、別のPRになります。`format:check`が落ちたら、整形し直してからマージしてください。
- busyboxの更新は自動でマージしません。busyboxはコンテナのヘルスチェックの`wget`に使っていますが、CIはサーバーが起動するところまでしか確かめないためです。PRのブランチで`docker compose up --build -d`を実行し、`docker compose ps`で`healthy`になることと画面が動くことを確かめてからマージしてください。
- Rattleのコンパイラのイメージ(`toolchain/Dockerfile`のubuntu)は対象にしていません。「Rattleを更新するとき」の手順で、手で上げます。

Dependabot security updatesも有効にしてあり、脆弱性のある依存には、週1回の確認を待たずにPRが来ます。

## ライセンス

[MIT](LICENSE)

コンパイラの[Rattle](https://github.com/anthropics/rattle)はこのリポジトリに含まれておらず、Apache License 2.0で配布されています。
