# TESTING — テストの層とカバレッジ計測

<a id="267326f7-e919-48f2-9737-fe0c0daec9d5"></a>

uniqnode のテストは 14 層ある。すべて `cargo test` で走り、決定論的である(乱数は種付き自前
生成器のみ、時刻への依存なし、待ちは条件ポーリング)。

| 層 | 場所 | 検証するもの |
|---|---|---|
| ユニット | node/src/*.rs の `#[cfg(test)]` | 純関数層: 暗号(RFC 8032・FIPS ベクタ、openssl 相互検証)、c1 正規形、CRC、ストアの回復・取り込みの成功系と拒否系 |
| 統合(API・MCP) | node/tests/api.rs, ingest.rs, fetch.rs, search.rs, rendition.rs, viewer.rs, query.rs, groups.rs, health.rs, sync.rs, distributed_search.rs, mcp.rs | 実プロセスの serve に対し、curl が組み立てる形の生 HTTP/1.1 で往復する(should/0138)。レプリケーションの受け入れ基準(複製が読める・停止に耐える・復旧で収束)を含む。URL からの取り込み(fetch.rs)は網に出ない: テストの中で 127.0.0.1 の別ポートに小さな HTTP サーバを立てて HTML・PDF・素文・転送・404 を返し、serve の `POST /v1/collections/{c}/fetch` と CLI の `uniqnode fetch` が同じ形で取り込むこと、404 は 502 で・画像は 415 で・file: と ftp: は 400 で断ること、名前を省くと URL から導かれ再取得が同じ名前への上書きになること、転送後の URL と curl の版が meta に残ること、curl の無い PATH では導入手順つきの 503 になることを見る。MCP は実プロセスの `uniqnode mcp` に Claude Code が実際に送る形の JSON-RPC を標準入力から流し、応答の出典と、標準出力に JSON-RPC 以外の行が 1 行も混ざらないことを検査する。書くツールは `--writable` を与えたときだけ一覧に載ること、add_document で入れた本文が直後の search に出典付きで出ること、許していないコレクションへの書き込みが理由つきで断られ serve の ref が変わらないこと、fetch_url が同じ TestSite から HTML を取り込んで落とした数を言うこと、ストアを直接開く形でも書けることを、転送する形と直接開く形の実プロセスで見る([docs/design/MCP.md](#dacd474d-424a-45d5-a278-766fc2465dd9)) |
| 運用ログ | node/tests/logging.rs | 実プロセスの serve に本番の呼び手と同じ POST /v1/search を投げ、データディレクトリに残った記録を読む: 既定でファイルが作られること、内容が標準エラーと一致すること、行頭に UTC の時刻が付くこと、小さな上限を注入して実際に回転し古い世代が消えること、既定の道に書けない(0500 の)ストアを指した mcp が XDG_STATE_HOME の下へ倒して最初の行に両方の道を残すこと、`--log` で明示した開けない道を指したとき倒さずに理由を言って提供は続けること([docs/design/LOGGING.md](#14a4e260-70af-4c52-9f19-1c116bddd004)) |
| 読み口 | node/tests/agent_door.rs | 実プロセスの serve を `--listen-agent 127.0.0.1:0` で起こし、標準出力の 2 本の `listening on` から主の口と読み口を読んで、両方に生 HTTP/1.1 で当てる: 許可表の各行(healthz、主の口と同じ node_id を返す status、search、objects のチャンク、citation、collections が門を通ること)が通ること、admin gc・shutdown・sync・pins・peers・refs・fetch・PUT・POST objects・rendition・referrers・closure・query・形の崩れた id・同じ path の別 method が method と path を言う 403 で断られ PUT がストアに届かないこと、peers 付きの search が 400、blob と c1 オブジェクトが id の形が正しくても 403、読み口が 127.0.0.2 に束縛したとき 127.0.0.1 の同じポートにつながらず主の口には許可表が掛からないこと、`--listen-agent` 無しでは標準出力が主の口の 1 行だけであること、塞がれたポートを指しても主の口が上がり失敗が serve.log に残りポートが空けば再試行で束縛すること、要求ごとに `agent <peer> <METHOD> <path> <status> <ms>` の行が残ること、mcp と viewer が `--listen-agent` を断ること。各試験の冒頭に、許可表のどの行を消すとどの assert が落ちるかを記す(should/0137)([docs/design/AGENT_DOOR.md](#02f79aec-2f12-41e6-bede-1557d4719e4d)) |
| 主の口 | node/tests/main_door.rs | 実プロセスの serve の主の口に生 HTTP/1.1 で当てる([docs/plan/API_AUTH.md](#abde9b3c-75f8-453b-988e-bfb1e178c771) の 1): ループバックの IP リテラルでない束縛先(0.0.0.0・[::]・IPv4 射影・10.10.128.1・localhost)と塞がれたポートを serve がストアを開く前に断ること、install も同じ束縛先を断ること、127.0.0.2 と [::1] と IPv4 射影の接続で自分の uid が通ること、`--main-allow-uid` から自分を外した serve が 403 を返し小さな要求には 403 が届き大きな本文と遅い相手は実行されずに期限の内に閉じられること、送ってすぐ閉じた接続(debug ビルドで鍵 `UNIQNODE_MAIN_TEST_HOOKS=1` と揃ったときだけ読む `UNIQNODE_MAIN_CHECK_DELAY_MS` で相手のソケットを FIN_WAIT2・TIME_WAIT の形にしてから判定させ、断りの判定が走った証を /v1/status の main_door で待ってから見る)が IPv4 と IPv6 で実行されないこと、判定の枠(16)・接続の枠(64)・断りの枠(8)の超過が応答を書かずに閉じられ枠が戻ること(枠の数は、主の口の判定を通らない読み口の /v1/status から条件待ちで読む)、断られる相手(同じ鍵と揃ったときだけ読む `UNIQNODE_MAIN_PEER_UID_FILE` で作る)が断りの枠を埋めても許す相手が通り、枠の外の断りが refused_unlogged に数えられること(同じ鍵と揃ったときだけ読む `UNIQNODE_MAIN_REFUSAL_DRAIN_MS` で断りの読み捨てを 30 秒に延ばし、8 本の断りを 1 本ずつ 403 まで確かめて枠を埋め切ってから残りを 1 本ずつ当てるので、枠の外の数は決まった値になる。枠の数の読みは、どれも期限付きの要求で行い、serve が応答しなくてもテストが止まらない)、鍵の無いテスト用の口が効かないこと、黙った keep-alive の接続が 5 秒で閉じられること、照会ソケットを作れない形(`UNIQNODE_MAIN_NETLINK_UNAVAILABLE`)の serve が起動時の自己試験に落ちて listening on を出さず 2 で終わること(設定が原因の失敗は 2、それ以外は 3)、TIME_WAIT が多数あっても判定の時間が伸びないこと、overflowuid を許す集合に入れた serve が起動を断り uid を写さない user namespace(`unshare --user`)の serve が自己試験で 2 で終わり(この 1 本は `#[ignore]` で、vega で回す)、写せない uid の接続が 403 になること、ブラウザの門が一覧に無い Host に 421・Origin 付きと cross-site に 403・単純な要求の 3 つの型と型の無い JSON に 415 を返すこと、install の起動の確認がサービスの利用者として主の口を探ること |
| バックアップ | node/tests/backup.rs | 本番の入口 `uniqnode backup` を子プロセスとして走らせ、写し先をストアとして開いて観測する: ロックを持ったまま開いてあるストアの隣で取った写しが全オブジェクトを持ち fsck が緑であること、2 回目が封印済みセグメントを写さず未封印だけ写し直すこと、写し先の封印済み pack を壊すと赤になり消せば写し直されること、derived・logs・tmp を写さず報告に名を出すこと、未封印の尻尾の切り詰めを `cut` で言うこと、写し元の MANIFEST に無い pack(回収済みの残骸。尻切れのものも)を写し先から消して `removed` で言い、写し元に MANIFEST が無いときの pack・reflog・設定ファイルは消さず `only in backup` で言うこと、逆向きの backup と fsck で復元できること([docs/mop/BACKUP.md](#e026a5e7-1ece-4f4e-b6b8-ee96c62883a2)) |
| GC | node/tests/gc.rs | 本番の入口 `uniqnode gc` と serve の `POST /v1/admin/gc` を実プロセスで走らせ、出力と終了コードと指したストアに残ったものを観測する: 小さい封印閾値で複数の pack に分けて上書きで孤児を作り、dry-run が pack ごとの行と集計を出して 0 で終わり packs/・reflog/・MANIFEST の中身と mtime が 1 つも動かず tmp/ が空のままであること、`--threshold` 0 と 1 で対象が変わり範囲外は usage で落ちること、回収が孤児を含む pack を書き直して生きているものが全件読め fsck が緑で used_bytes と packs/ のディスク上の合計が減り旧 pack が消えて新 pack が MANIFEST に載ること、2 回目が参照表(derived/refs/)を流用して mtime を動かさないこと、admin の dry_run と不正なボディの 400 と走っている間の 2 つ目の 409、B の後で止めている間に GET が答え孤児を指す新しい ref と put し直しが生き返って再起動後も読めること、serve がロックを持つストアには 1 で終わり serve が生きていること、ストアでない場所は初期化せず 1 で断ること([docs/design/GC.md](#9b1ceac3-f3cf-4595-87cb-6e40ce0900e5)) |
| 検査は状態を作らない | node/tests/fsck.rs | 本番の入口 `uniqnode fsck` を子プロセスとして走らせ、終了コードと指した場所に残ったものを観測する: 空のディレクトリと存在しない道には理由を言って 1 で終わり node_key も MANIFEST も作らないこと、封印前で MANIFEST の無い在るストアには緑であること、復元先を先に fsck しても続く逆向きの backup が断られず同じ node id で戻ること、status も初期化せず init だけが作ること([docs/mop/BACKUP.md](#e026a5e7-1ece-4f4e-b6b8-ee96c62883a2) の「復元」) |
| インストール | node/tests/install.rs | 本番の入口 `uniqnode install` を `--unit-dir`(作業ディレクトリ)と `--no-start` で子プロセスとして走らせ、置かれたものを観測する: バイナリが走らせた実行ファイルと同じ中身で実行でき、unit 4 本が docs/mop/systemd/user/ の現物と一致し、drop-in 3 本に指定した値と置いたバイナリを指す ExecStart= が載り、再実行しても同じ結果になること。/tmp の下のストアは何も置かずに断ること、知らない引数は usage で落ちること、ロックの探りが実プロセスの serve が開いているストアを見分けること。daemon-reload まで行う設計なので systemctl が PATH に無い機械ではその 1 本だけが前提を出力して戻る(should/0128 の規約からの逸脱で、理由はテストの冒頭に記す)([docs/mop/SYSTEMD.md](#7de68e4a-e6a6-4930-8cc7-a56f90f522e2)) |
| クラッシュ | node/tests/crash.rs, gc_crash.rs | 書き込み中の実プロセスを位置を変えて5回 SIGKILL し、毎回の回復と fsck 全件パス。回収(gc)は debug ビルドだけが読むテスト用の口 `UNIQNODE_GC_CRASH_AFTER` で各相(S・B の途中・C-1・C-2・C-3)の直後に abort させ、開き直しの fsck が緑で生きているものが全件読め、孤児は消えているか次回の対象として残っているかのどちらかで、tmp/ の書きかけと MANIFEST に無い pack を回復が片づけること、S と C の間に追記があるときの C-2 の後(C-1 の順序)、MANIFEST を失ったストアでは残骸の規則を使わず fsck が事実として報告すること([docs/design/GC.md](#9b1ceac3-f3cf-4595-87cb-6e40ce0900e5)) |
| 書き込みの失敗 | node/tests/append_failure.rs, append_failure_serve.rs, install.rs | ストアの持続的な書き込みに失敗を注入し、失敗した要求が書けない状態(SPEC §5.3)の誤りを受け取り、以後の書き込みの入口が全部断り、読み出しが正しい中身を返し、開き直したストアが応答済みの書き込みを 1 つも欠かないことを、ストアの層と、serve・CLI の実プロセス(503 の本文と案内、`POST /v1/sync`、query と rendition、/v1/status の writes_disabled)で見る。注入の口は debug ビルドにだけ在り(node/src/fault.rs は `cfg(debug_assertions)`。release には環境変数を読む口も注入の型も abort の枝も無い)、それに頼る試験は `#[cfg(debug_assertions)]` で `cargo test --release` では走らない。字句は `UNIQNODE_APPEND_FAULT=<種類>[@pack\|@reflog]:<何回目>`(プロセスの中では `Store::inject_fault` に同じ字句)で、種類は before・`torn:<n>`(n バイトだけ書いて ENOSPC。`torn:5@pack:2`、`torn:5:1` のように `torn:<n>` が種類の字句)・sync・sync-keep(切り詰めも失敗させる)・nospace-sync・dirsync・manifest・manifest-dirsync・gc-dirsync・open-sync(開くときの sync の 1 つ)と、abort する crash-before-dirsync・crash-before-sync(全部を write した後・sync の前)・crash-in-node-key(node_key を tmp/ に書いて sync した後・rename の前)。何回目は 1 から数え、その種類が掛かりうる操作だけを数える(追記の種類は追記ごと、dirsync と crash-before-dirsync は新しいファイルを作った追記ごと、manifest と manifest-dirsync は MANIFEST の書き込みごと、gc-dirsync は GC の D の sync ごと、open-sync は開くときの sync の 1 つごと、crash-in-node-key は node_key の作成ごと)。`@pack`・`@reflog` は追記と新しいセグメントの種類にだけ付く。開くときの sync は、`UNIQNODE_SYNC_LOG=<道>`(debug ビルドだけが読む)に成功した sync を 1 行ずつ(`file <道>` か `dir <道>`)書かせ、標準出力の応答と同じファイルへ O_APPEND で書かせて、行の順で応答より前に済んだことを見る。install の経路の sync は、`UNIQNODE_INSTALL_ABORT_AFTER=mkdir\|synced`(debug ビルドだけが読む。経路を mkdir した後・sync の前か、ストアと写し先の経路の sync の後・daemon-reload の前で止める)で systemctl に触れずに見る |
| モデル(実装) | node/tests/sync_model.rs | 実装そのもの(Store + sync の核)を種付き乱数で駆動: 書き込み・tombstone・意図的 dangling・同期・再起動を無作為に交錯させ、全対同期後の収束・閉包完全性・fsck 健全を検証する |
| モデル(仕様) | sim/ | 仕様 §8(レプリカ・健全性)の離散イベントシミュレーション。実装に先行して規則の安全性を検証した([docs/analysis/20260815-replica-model-simulation.md](#31e38823-b783-4dfe-bc7c-3cd268f5e7b4)) |
| 評価(順位の質) | node/tests/eval.rs | 固定の小コーパスと「クエリ → 正解チャンク」対で検索方式の Recall@k と MRR を測り、現在の実測値を基準線として固定する。方式を差し替えて数値を比べる差し替え点も同じ層にある([docs/design/EVAL.md](#1109a04b-923e-4493-8f00-d704047d6a2a)) |
| 文書の衛生 | node/tests/repo_hygiene.rs | 追跡している散文そのものを機械で検める: policy 集の形と retired stub、SPEC・docs・ソースからのポリシー参照が実在の番号を指すこと、docs の UUID アンカーが定義され一意で解決し、文書名を名乗るリンクの字面が行き先と一致すること、強調の太字を使っていないこと、lock を「ロック」と書き U+9320 の字を使っていないこと(CLAUDE.md の用語の裁定。ソースと unit も対象) |

敵対系も欠かさない: 改竄レコード(署名不正)、seq の飛び、要求 ID と異なるバイト列を返す
不正ピア、封印済みセグメントの破損、二重オープン。これらは「拒否されること」をテストする。

外部コマンドを前提とするテストは、そのコマンドが無い環境で黙って飛ばさず、必要なバイナリ名と
導入手順を示して失敗する。飛ばして緑にすると、検証したのか検証を諦めたのかが結果から区別
できなくなる(should/0128)。

CI(.github/workflows/check.yml。vega の runner のコンテナで走る)で回すテストは、ほかのサービスに頼らない
(2026-12-09 の利用者の指示で uniqnode に CQ を置いたときに、lamalium の CI と同じ規則を当てた)。
実際の埋め込みモデルとリランカーが付ける順位を見るテストは 4 つ(埋め込みと融合が記録した基準の数値を
保つことの確認、語句の重ならない質問と文書の組に意味検索が届くことの確認、検索 API を通して言い換えの
質問を引くもの、リランカーが候補を並べ替えることの確認)で、`#[ignore]` を付けてある。
user namespace を作るテスト(serve_in_a_user_namespace_without_a_uid_map_refuses_to_start)も、docker の
既定の seccomp が user namespace を作らせないので `#[ignore]` である。`#[ignore]` のテストは、実行結果に ignored として
件数が出るので、黙って飛ばしたことにはならない。モデルを替えたときや、それらに触れる変更では、vega で
`cargo test -- --ignored` を付けて回す。そのときは、実際に 1 本埋め込んで(または 1 組採点して)みて
届かなければ、待ち受けるべきアドレスと llama-server の起動コマンドを示して落ちる。生存の判定を実際の
埋め込みで行うのは、llama-server の GET /v1/models の capabilities が埋め込み対応の判定に使えないため
でもある([docs/design/SEARCH.md](#19574e78-9bf5-4f87-a4c2-c4a10222c580))。

serve と埋め込みサーバのやり取りだけを見るテスト 2 つ(hybrid で BM25 が一件も一致しなかったときに
埋め込みの結果だけを使ったことを応答に書くことの確認と、serve が書き込みの後に無いベクトルを裏で埋めて
次の検索の応答が被覆の欠落を書かなくなることの確認)は、テストの中で 127.0.0.1 に立てる偽の埋め込みサーバ
(node/tests/common/mod.rs の FakeEmbedder。同じ入力に必ず同じベクトルを返す)を指し、CI で走る。

埋め込み層の残りは、サーバを要求しない純粋なテストの側にある。RRF の融合(固定した順位の列に
対する手計算)、コサイン、ベクトルのキャッシュの往復(追記の途中で止まった末尾を捨てて何バイト
捨てたかを数える経路を含む)、応答 JSON の読み取りの拒否系、chunked の HTTP 応答の組み立て直しは
どれも単体テストである。劣化の経路(埋め込みサーバに届かないときに BM25 で答え、method と
degraded がそれを言う)も、届かないアドレスを指せば足りるのでサーバを要求しない。要求するのは
「実際のモデルが付ける順位」を見るテストだけである。

## 方針(lamalium の COVERAGE.md から輸入)

- カバレッジは計測のみで、ゲート条件(閾値)は設けない。行が通ったことと挙動が検証された
  ことは別物であり、数値目標化は薄いテストを誘発する。低下時に差分を見る運用にとどめる。
- 新しいテストは挙動を検査し、失敗時に期待と実際を語る(should/0125)。バグ修正には欠陥を
  復元して赤を確認したテストを添える(should/0137)。
- 検索の順位の質も同じ扱いである。評価ハーネスの基準線は現在の実測値であって目標値ではなく、
  テストの仕事は順位が黙って悪化したことの検出にとどまる。閾値を先に書いて実装をそれに合わせに
  いかず、意図して数値を動かしたときは実測し直してリテラルを置き換える
  ([docs/design/EVAL.md](#1109a04b-923e-4493-8f00-d704047d6a2a))。

## 計測手順

```
rustup component add llvm-tools-preview
cargo install cargo-llvm-cov
cargo llvm-cov --summary-only     # テキストサマリ
cargo llvm-cov --html             # target/llvm-cov/html/index.html
```

計測値は区切りごとに docs/analysis/ に記録する(このファイルには写さない — 古びるため)。
