# COMMIT-QUEUE — uniqnode の変更を main へ入れる(ラベル `cq` の Commit Queue)

<a id="1df91ea3-07a5-422f-9c9d-83c9f9a7b8ae"></a>

読み手は、uniqnode の変更を main へ入れたいセッションとエージェント(ホストの Claude と Codex、プロジェクトの
スレッド、サブエージェント)である。

uniqnode の main を進めるのは、vega の Commit Queue(CQ)だけである。CQ は lamalium の `host ci-vega`
(vega のシステムサービス `lamalium-ci-vega`)の中で動き、lamalium の main と同じ形で uniqnode の main を
進める(利用者の指示、2026-12-09T03:17Z「uniqnodeにもlamaliumと同様の、自動更新されるCI、CQを用意せよ」)。
仕組みの全体は lamalium の docs/design/CQ-DEPLOY.md の「uniqnode の CQ」と「CQ の判定」のセクションにある
(別のリポジトリなので、#uuid の参照では指せない)。CQ のコードは lamalium の main に入れば vega で自分を
更新するので、uniqnode の側に手順は無い。

## 送り手の手順

1. 最新の `origin/main` からブランチを切って変更を作り、コミットする。merge commit は作らない。ブランチの
   名前は `A-Z a-z 0-9 . _ / -` だけを使う。
2. 設計の変更・修正・実装は、README の「開発の作法」のとおり、異なる種類のモデルのレビューを統合の前に
   通す。
3. 手元で `cargo test --no-fail-fast` を回す。workflow `check` の job は、PR そのものでは飛ばされ、CQ のまとめの PR
   でだけ走るので、テストの失敗は手元で先に見つける。手元で落ちるテストがあれば、変更が原因でないかを確かめてから送る。
4. ブランチを origin へ push し、main への PR を開いて、ラベル `cq` を付ける。ラベルが統合の依頼である。
   - CQ は `cq` の付いた PR を古い順にいくつかまとめ、main の上へ順にリベースしてブランチ `cq-batch`(先の
     まとめの検査が走っているあいだは `cq-batch-next` か `cq-batch-next2`)へ push し、そこからのまとめの PR の
     `check` で一度に検査する。`check` は vega の runner のコンテナで `cargo test --locked --no-fail-fast`
     を走らせる(.github/workflows/check.yml)。
   - `check` が通ると、CQ は main をまとめの先端へ fast-forward し、PR のブランチをまとめの中の最後の
     コミットへ進め(GitHub は PR を merged と表示する)、`cq` を外して main の SHA をコメントする。
   - 入れられないとき(`check` の失敗、main やほかの PR との衝突、merge commit など)は、CQ が `cq` を
     外して `cq-failed` を付け、理由をコメントする。コメントと `check` のログを読み、ブランチを直して push し、
     `cq-failed` を外して `cq` を付け直す。
   - `cq` が付いているあいだは PR へ push しない。まとめが作り直しになる。main の上へのリベースは CQ が行う。
5. main へ自分で push せず、GitHub のボタンで merge しない。
6. vega の uniqnode のサービスへのデプロイは、vega の自動更新(docs/mop/SYSTEMD.md の「自動更新」)が
   main を追って行う。

## CI で回すテスト

CI の `check` は、ほかのサービスに頼らないテストだけを回す。実際の埋め込みモデル(127.0.0.1:8083)と
リランカー(127.0.0.1:8084)を使うテストと、user namespace を作るテストは `#[ignore]` にしてあり、CI では
走らない。モデルを替えたときや、それらに触れる変更では、vega で `cargo test -- --ignored` を付けて回す
(docs/design/TESTING.md)。
