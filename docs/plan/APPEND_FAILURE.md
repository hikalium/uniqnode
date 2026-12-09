# APPEND_FAILURE: ストアの書き込みに失敗した後、応答済みの書き込みを失わない(設計草案)

<a id="d973833f-4e2b-4fc8-8a49-42f6821b6a7a"></a>

## 絞り直しの案(2026-10-25。まだ採っていない)

この文書の第 31 版(2026-10-01)は、操作者の 2026-10-06 の指示(個人のためのサービスなので、運用の手続きと
作り込みを省き、安全を保ったうえで最も簡素で速い形を選ぶ)より前に書いた。残りの S1b〜S1d を、FEED の
F2(lamalium の文書の毎時の取り込み)が要る最小の範囲へ絞る案をここに置く。実装はまだしていない。
採るなら、S1b に取りかかる前にこのセクションで下の本文と段取りを置き換え、消す本文は git の履歴に残す。

F2 が要るのは、「書き込みの I/O の誤りの後に 200 を返した保存が、後で黙って消えない」ことである(FEED の
「失敗の境界」)。1 つの serve の中では S1a がそれを既に満たす。誤りの後は全ての書き込みを 503 で断り、読み出しと
検索は続ける(SPEC §5.3。node/src/store.rs の `WriteFailure` と `FailureKind`)。NoSpace は切り詰めが永続して
から入り、空きを作って開き直せば安全に戻る。残る穴は 1 つで、kind が Io の誤りの後に、ホストを再起動せずに
serve が起こし直されると(配備のし直し、OOM)、page cache に残った末尾の後ろへ書き込みを再開し、次のホストの
再起動で応答済みの書き込みが切り捨てられうることである(方針 5 の冒頭)。開くたびの sync(方針 1a)はこの穴を塞がない。
Linux は fsync に失敗した dirty page を clean とマークして捨てることがあり、新しい serve の sync はその誤りを報告せず
成功を返しうるからである(欠陥 9)。

案は、この穴だけを塞ぐ。

- 残す(マーク): 書く入口の開く道は、データのディレクトリのマーク `io-hold` を大きさを固定(4 KiB)して作り(初めてのときに
  `fallocate` で領域を確保して sync する)、中身を「誤り無し」にしておく。マークを作って sync するのは、開くときの
  sync より前である。ストアが Io の誤りを受け取ったときは、
  確保済みの同じ場所へ `pwrite` と `fdatasync` で「Io」と boot_id と時刻と CRC を上書きする(方針 5 のマークと同じく、
  確保済みの領域への上書きは新しい領域も新しい項目も要らない)。上書きするのは、書けない状態の kind が Io に
  なったとき(切り詰めを試みる前)と、開く途中の recover と開くときの sync(`sync_on_open`)が EIO などの誤り
  (S1a の追記の側で kind が Io になるもの)を受け取ったとき(開くことを断る前)の両方である。後者が要るのは、前の serve が sync の前に落ちて書き戻しの EIO を誰も
  受け取っていないとき、新しい serve の開くときの sync がその EIO を 1 度だけ受け取り、起こし直された次の
  serve の sync は成功を返すからである。
- 残す(開き方): 書く入口の開く道は、マークが「Io」で、読めて boot_id が今と同じなら、書けない状態(kind は Io)で開いて
  読み出しを答える。boot_id が違えば(ホストを再起動した後)マークを「誤り無し」へ上書きして普通に開く。読めないマークは、
  同じブートか分からないので書けない状態で開く。書けない状態で開いた serve は、複製の口(`/v1/replication/signers`
  と `refs`)を 503 で断る。page cache にだけあるかもしれないレコードを走査が採ってピアへ渡すと、ホストの再起動の
  後に seq が 2 系統に割れ、ピアが応答済みの方を `AlreadyKnown` として捨てるからである(方針 5。第 14 版への Claude
  のレビューの高 1)。読むだけの命令(status・fsck など)は、マークを読むだけで sync をしない読むだけの走査で開き
  (「命令ごとの開き方」の表を残す)、開くときの sync で EIO を受け取って消費しない。
- 残す(道具): `uniqnode release-hold <dir>`(umount・fsck・mount し直しの後にマークを「誤り無し」へ戻す)と
  `uniqnode hold-status <dir>` の 2 つの CLI、docs/mop/SYSTEMD.md の字句を CLI の名と照らす repo_hygiene の試験、
  backup の `not_copied` への `io-hold` の追加、unit の注記(「fsck なしで回復する」)の直し。backup はマークが「Io」か
  読めなければ写さずに理由を出して止まる。install は、配備で serve を起こし直す前に `/v1/status` の
  `writes_disabled` の kind が io なら起こし直しを断る。大きさは S〜M と見込む(見込みで、測っていない)。
- 省く: `Running` と `Clean` の状態を持つ `open-marker`、それを正しく保つための `CloseHandle`(書き込みの番の
  数え値、閉じる要求、`OpeningGuard`)、SIGTERM と SIGINT の受け取り、Store の Drop、unit の ExecStop と
  `OOMScoreAdjust`、S1c の全体(ロックの socket の照会、世代のディレクトリ)、S1d の全体(戻す前の検め
  `legacy-rollback-preflight`)。これに伴い「操作者への問い」の 2 つ(S1c の範囲、S1d を反映のゲートに残すか)と、
  S1d の前の vega の wg1.conf の確かめの依頼も要らなくなる。
- 毎日の使い方で良くなること: 第 31 版の S1b では、同じブートの中で serve が OOM や SIGKILL で落ちると、ホストを
  再起動するまで保存が 503 になる(下の「日々の運用に持ち込むコスト」)。vega の再起動は lamalium の LLM(8082)と
  uniqnode の埋め込み・rerank(8083・8084)も止める。案ではこれが起きない。マークを書くのは Io の誤りを受け取ったとき
  だけで、誤りの無い異常終了の後は、開くたびの sync(方針 1a。S1a で入った `sync_on_open`)が通れば普通に書ける。
- コスト(受け入れる穴): Io の誤りを受け取ってからマークを上書きし終えるまでにプロセスが殺されたとき、または上書きその
  ものが失敗したとき(ディスクが壊れかけている)は、マークが残らない。そのときの次の serve は書き込みを再開し、今と同じ
  失い方が起こりうる。マークを書けなかった serve は終了せず書けない状態のまま答え続ける(方針 6)ので、起こし直される
  のは OOM、手で止めたとき、配備(install)のときである。配備は上の install の断りで減らすが、OOM と手で止めた
  ときは残る。第 8 版が誤りを見た後にマークを書く形を捨てた理由はこの穴(第 8 版への Codex の再レビューの高 1・2)で、
  案はそれを個人のサービスとして受け入れる。誤りでファイルシステムが読み出し専用に付け直された
  (`errors=remount-ro`)ときはマークの上書きも失敗するが、その間は次の serve の書き込みも全て失敗して書けない状態に
  入るので、この形では失わない。上書きが途中で切れて読めないマークが残ると、ホストを再起動しても boot_id を比べられない
  ので、`release-hold` を打つまで保存は 503 のままになる。vega の Io の誤り自体の起きる頻度は記録が無く、分からない。
- 戻し方: この段より前のバイナリ(S1a を含む)はマークを読まないので、戻すのは普通の install でよい。マークが「Io」のまま
  戻すと、旧いバイナリは Io の後のストアへ書き込みを再開する(今の挙動と同じ)。戻す前に `hold-status` を 1 度見る、
  と docs/mop/SYSTEMD.md に 1 行書く。
- 段取りへの影響: F2 の前提は S1a と上の 1 段になり、本番への反映は S1c の裁定と S1d を待たない。採るときは
  docs/plan/FEED.md の 2 か所(「F2 は S1 の全体を前提にする」と、無事に終わらなかった serve をホストの再起動で戻す
  という戻し方の要約)も同じ変更で直す。unit の変更(ExecStop)が無くなるので、vega の旧い名の unit から
  `@default` への移行を S1 のために急ぐ理由も無くなる(API_AUTH の A2 のための移行は別に残る。実装のときに確かめる)。

版: 第 31 版(2026-10-01)。第 30 版(6d1a38a)への Codex と Claude のレビューを取り込んだ小さな直しの回である(第 30 版の「改訂を止める」を 1 度破った理由は「段取り」の「第 31 版の記録」)。Codex 高 1: 起こす依存の先を型(target・slice・mount・device・swap)だけで通すのをやめ、vega の実物から `systemctl show` で読んだ名の「標準の基盤の依存の先」の一覧(sysinit.target・network-online.target・nss-lookup.target・-.mount・tmp.mount・-.slice・system.slice・テンプレートの slice・`system-wg\x2dquick.slice`)の項目と、LoadState・FragmentPath・drop-in の無いこと・自身の起こす依存の先の集合(sysinit.target は集合を固定せず active を求め、中身の変化を既知の限界にした)が一致するときだけ辿らずに通し、一覧に無い target などは辿らずに断る(辿ってもベンダーの service で結局断り、実装と数えの面だけが広がるため)と決め、target→service の間接の形を断る据え物と、標準の基盤の項目の実物の JSON の据え物を足した(方針 5 の「起こす依存の先」)。Codex 中 2・Claude 中 2: 「操作者への問い」の案 3 を、全部のストアの hold-status が 0 のときだけ 5 へ進む形に絞り(保留のまま旧いバイナリで進めるのは案 3 の外で、別の裁定が要る)、結果の 503 のコストと推す理由をそれに合わせ、5 を docs/mop/SYSTEMD.md の戻す命令の本体と同じ中身(差し替え、固定した退避の units.tar.gz からの展開と `@default` を起こさないこと、daemon-reload、`inet uniqnode_default` の削除、旧い名と graph_a・graph_b の serve・viewer・graph-pull と backup の timer の enable と起こし)に書き、落とせば止まったままになる口(7442〜7445・7452・7454 ほか)を書いた。Codex 低 3: docs/mop/SYSTEMD.md の `settle` が期限を窓の前と成功の前に確かめ、`systemctl show` を `timeout` で、curl を残りの時間で縛るよう直した。Claude 中 1: S1d のゲートの輪(vega に S1d 以後をデプロイしての `--stage running` を求めるが、デプロイすることが本番への反映で、反映は S1d を待つ)を、main に入れる条件(据え物の試験と vega の実物の JSON の据え物)と、本番への 1 回の反映の直後の受け入れ(vega で `--stage running` が 0)に分け、受け入れが 1 なら直すまで検め付きの戻す道は無く、その間は案 3 の手順を使うか戻さないと書き、案 1 の結果を合わせた。Claude 低 1: S1d を始める前の操作者への依頼(vega の /etc/wireguard/wg1.conf の `PreUp`・`PostUp`・`PreDown`・`PostDown` を root で読むだけ。まだ送っていない)を「段取り」に足し、vega の unattended-upgrades が wireguard-tools を更新すると wg1 の項目が一致せず戻す道が断られることを既知の限界と断りの標準エラーに足し、代わりの `--after` を外した install のコスト(読み口 7441 の束縛が wg1 より先に走る)を書いた。Claude 低 2: 遅れの量にありそうな形(S1d も S1c も S1b の後に始まるので S1d が最後に終わり、遅れはおよそ L と M の差、S1c の裁定が C なら L の全部、案 1 では受け入れの確かめも加わる)を足した(FEED 第 17 版も揃えた)。S1c の本文と「裁定の後に扱う指摘」は操作者の裁定待ちのまま動かしていない。第 30 版(2026-10-01)。第 29 版(fb9835b)への Codex と Claude のレビューを取り込んだ。起こす依存の先は、`masked` なら通す規則をやめ、コードの定数の「安全と確かめた依存の先」の一覧(今は wg-quick@wg1.service。FragmentPath とそのバイト列の sha256、drop-in の無いこと、Environment、ExecStart・ExecStop・ExecReload の行の字句、Exec* の道の realpath と `st_dev`・`st_ino` の対、/etc/wireguard/wg1.conf に `PreUp` などの鍵が無いことを vega で読むだけで確かめた値で固定する)と一致する `Wants` の先だけを走ったまま通し、他は `masked` でも断って、直し方を依存の無い形での install の打ち直しだけにした。これで mask が要らなくなり、mask が走っている unit を止めないこと(Codex 高 1)、`Requires=`・`BindsTo=` の先の mask が親を起こせなくすること(Codex 中 5)、runtime の mask が再起動で外れることと、やめるときと上げ直した後の unmask の案内の漏れ(Claude 低 2・Codex 低 7)が消えた。vega の `--stage running` の確かめは、平常の vega では Claude Code のセッションの共有のバイナリの `uniqnode mcp` が unit の外で走るので 0 になりえなかった(Claude 中 1)。条件を終了コード 0 と `end` の行、前提を vega の Claude Code のセッションを全部閉じることと定め(「閉じずに 1 で mcp の行だけ」の案は、検めの出力の約束を広げるので採らなかった)、閉じるコストを「最終目標とのつながり」に足し、据え物の期待値の食い違い(wg1 が loaded で 1 とする項と、実物の graph_a で 0 とする項)を一覧の規則で揃え、実物の据え物に wg-quick@wg1.service を足した(Claude 中 1)。状態の読みは、中身を先に `cat` で全部読み、その終了コードを確かめてから行を検め、失敗では配列も状態も変えない(Codex 中 2)。やめる道の 3 は、検め手のファイルの有無に依らず共有のバイナリの `--probe` を求め、ファイルがあれば一致も求める(採ったかの記録を状態に残す案は、要る性質を `--probe` が確かめるので採らなかった。Codex 中 3)。起きたかの確かめは、/v1/status の後に MainPID・NRestarts・ActiveEnterTimestamp を読み直して変われば安定の確かめからやり直し、90 秒を `SECONDS` の実の経過時間で数える(Codex 中 4)。「操作者への問い」の案 3 を、再起動の前に差し替えず、再起動の後にどの unit も起こす前に S1b 以後のバイナリの hold-status で手で書いた 3 つのストアを検め、保留か誤りなら止まって操作者に問い(release-hold は自動で打たない)、その後に差し替えて旧い名の unit を起こす形に直し、検めを通らないマークが残ったストアは上げ直した後に release-hold まで保存が 503 になるコストと、ストアの一覧を手で書くので「unit の数えに依らない」利点が弱まることを書いた。大きさ S と推す案 3 は変えていない(Codex 中 6・Claude 中 3)。次に実装するのは S1a、その次が S1b で、S1d は S1b のマークと hold-status に依るのでその後(案 1 ではゲートの前、案 2・案 3 ではゲートの外)と直し、F2 の遅れを S1d の日数でなく、S1d が S1a〜S1c・S1c の裁定・API_AUTH の A4 より後に終わる分と書き直した(FEED 第 16 版も揃えた。Claude 中 2)。default-active から一回走る service を外し、`Type=oneshot` で `RemainAfterExit=yes` の数えた unit は検めが断る(Claude 低 1)。やめる道の 3 の旧い名の検めに 4 つの `.d` のディレクトリを足した(Claude 低 3)。文書の改訂はこの版で止め、残る端の形は S1d の差分とその据え物の試験で閉じる(「段取り」)。S1c の本文と「裁定の後に扱う指摘」は操作者の裁定待ちのまま動かしていない。第 29 版(2026-10-01)。第 28 版(9edcd73)への Codex と Claude のレビューを取り込んだ。指摘は全部、方針 5 の「戻す前の検め」と docs/mop/SYSTEMD.md の旧い名の unit へ戻す命令と「最終目標とのつながり」に当たる: 第 28 版は読み込み済みの unit の一覧を unit のファイルと drop-in の和に置き換えたために、enable せずに起こしたテンプレートのインスタンス(とくに待つ間プロセスの無い timer)と、drop-in の名が `override.conf` でないインスタンス(`10-local.conf`、`/run/systemd/system.control` の `50-*.conf`)を漏らしたので、`ListUnitsByPatterns` を和に戻し、UnitPath の各ディレクトリの drop-in は全部の `*.conf` から名を取り、`*.upholds/` も見て、service と timer でない `uniqnode-*`(socket・path など)は断り、出力の名を Id にして問い合わせた名と違えば断り、同じ Id は 1 度だけ数える(Codex 高 1・Claude 中 1)。やめる道の 3 は、固定した退避を解けないときと `cmp` が 2 以上のときも断り(一致・不一致・比べられないを分ける)、共有のバイナリが採った検め手と同じとき(検め手が無ければ新しい `--probe` で S1d 以後と確かめた版のとき)だけ進み、旧い名の unit が /etc/systemd/system に無く止まっていることを確かめてから起こす。やめる道の順を 2・1・3 にし、2 の install は S1d 以後で検め手と同じコミットの checkout から打つと書いた(Codex 中 2・Claude 中 3)。状態のファイルは、不在と、在るが読める通常のファイルでない形(ディレクトリ・symlink・壊れたリンク・読めない)を分け、後者と読みの失敗では消さず、本体とやめる道で同じ読み方を使う(Codex 中 3)。node/src/json.rs が `true` と `false` を値の無い同じ `Json::Bool` に読むので、`Json::Bool(bool)` への拡げと、生の busctl の JSON で真偽を分ける試験を S1d に足した(Codex 中 4)。起こす依存の先は、止めておいても親が起こし直すので、`masked` のときだけ通し、そうでなければ断る(直し方は `systemctl mask --runtime` か、その依存の無い形での install の打ち直し。Codex 中 5)。serve と viewer は `Restart=on-failure`・`RestartSec=2s` なので、1 度の active を確かめとせず、10 秒続けて同じ MainPID・NRestarts・ActiveEnterTimestamp で active なことを求め、serve には install と同じ /v1/status の node_id の確かめを足した(Claude 中 2)。「最終目標とのつながり」に、S1d の大きさが S1 の本番への反映と FEED の F2 を遅らせることを書き、S1d を反映のゲートから外す案を「操作者への問い」に置いた(Claude 中 4。決めていない)。vega の旧い名の serve の実物の busctl の JSON は、移行の前に root 無しで取ることにして本番への反映の前提に足し、GetAll の引数を `s org.freedesktop.systemd1.Unit` と `s org.freedesktop.systemd1.Service` に直した(Claude 中 5)。検め手を言う字句を S1d 以後に揃え、S1b 以後で S1d より前のビルドを vega のどのインスタンスにもデプロイしないと書き(低 1)、検め手を採るときに sha256 と mtime を記録して今の共有のバイナリと違えばそう言い、検め手は最後の install と同じコミットのものと書き(低 2)、`@default` を default-enabled と default-active から外す命令も添え(低 3)、inode を `st_dev` と `st_ino` の対で比べ(低 4)、3 と 1 が混ざるときの終了コードを 1 と定め(低 5)、vega の `--stage running` の確かめの命令を pipefail・`exit status:` の行・絶対の道の ts と tee・明示のアカウントの形にし(低 6)、「設計の版を 20 重ねた」を直し、やめる道の最後の削除の失敗に理由を言わせた(低 7)。「最終目標とのつながり」の「端の形が試験で閉じ」は言い過ぎなので改めた(Codex の注)。レビューの勧めに従い、この版で文書の改訂を止め、S1d とその据え物の試験の実装に移る(「段取り」)。S1c の本文と「裁定の後に扱う指摘」は操作者の裁定待ちのまま動かしていない。第 28 版(2026-10-01)。第 27 版(d02d1f3)への Codex と Claude のレビューを取り込んだ。指摘は全部、方針 5 の「戻す前の検め」と docs/mop/SYSTEMD.md の旧い名の unit へ戻す命令に当たる: 検めは unit を D-Bus の `ListUnitsByPatterns`(読み込み済みの unit だけを返す)で数えていたので、止めて disable した `@default`、止めた後に systemd が捨てた unit、tar から展開しただけの旧い名の unit とそれらのストアを漏らし、命令が旧いバイナリで起こしえた。unit のファイル・インスタンスの drop-in と wants の symlink・LEGACY_UNITS・退避の要素・命令の状態(新しい `--state`)の和を取り、各々を `LoadUnit` で読み込むだけしてから性質を読む形にし、記録があるのに数えられない unit を断り、命令の側も各検めの後に起こす記録のある unit が出力に全部あることを確かめる(Codex 高 1・Claude 高 1)。install が描かない unit は、拒みの一覧(対象のバイナリを走らせない)をやめ、Exec* の道を realpath と inode で明示の許しの一覧(vega では /usr/bin/curl だけ)と比べ、cgroup の中を除くのは描いたものと一致した unit と旧い名の unit だけにした(Claude 高 2)。読み戻した Options が install の `normalize` と検めを通り `normalize` で変わらないことを求め、`tool_path` と `firewall_backend` を読み戻しの入力として挙げた(Claude 中 1)。出力を数えた unit の全部と定めた(Claude 中 2)。D-Bus と tar を絶対の道の busctl と tar の子プロセスで読み、差し替えられる層を据え物の境にし、検めを S1b から別の段 S1d(L。本番への反映の前に入る)に分けた(Claude 中 3。分ける方を採った理由は「段取り」)。vega の実物の busctl の JSON を据え物に取り込むことと、S1d をデプロイした後に vega で `--stage running` が 0 を返すことを完了条件に足した(Claude 中 4)。やめる道の 3 は、打つたびに状態を読み直して検め、enable と restart の終了コードを捕らえ、全部が通ったときだけ状態と検め手を消す(Codex 中 2・低 5)。検め手は候補と採ったものを分け、最初の検めが 0 で出力が読める形のときだけ採る(Codex 中 3)。状態の最後の行が改行で終わらなくても読み(Codex 低 4)、固定した退避の検めで止まったときは何も変えていないと言い(Claude 低 3)、検め手を戻し終えたときとやめ終えたときに消し(Claude 低 4)、やめる道の 2 を旧い名のどの unit のファイルがあっても出し(Claude 低 5)、UnitFileState を enabled・disabled・static・indirect に限り(Claude 低 6)、`--after` から描く `Wants=` の先を既知の限界に足し(Claude 低 7。許しの一覧を当てない理由は方針 5)、`NeedDaemonReload=no` を求めた(Claude 低 8)。「最終目標とのつながり」のコストに S1d の大きさと vega での確かめの依頼を足した。S1c の本文と「裁定の後に扱う指摘」は操作者の裁定待ちのまま動かしていない。第 27 版(2026-10-01)。docs/mop/SYSTEMD.md の旧い名の unit へ戻す命令の、シェルで書いた門は、レビューのたびに unit が検めたものと別のストアを開く systemd の設定をもう 1 つ見つけられてきた(第 26 版への Codex のレビューは、`Environment=` を上書きする `EnvironmentFile=`、`WorkingDirectory=` に対して解かれる相対の `UNIQNODE_DATA_DIR`、`RootDirectory=`・`RootImage=`・bind mount を挙げた)。シェルではこれらを漏れなく数え上げられないので、unit・ストア・プロセス・保留の検めを S1b 以後のバイナリの `uniqnode legacy-rollback-preflight <固定した退避> --stage running|stopped` に移し、S1b の中身と完了条件に足した(方針 5 の「戻す前の検め」。unit は install の描くものと性質ごとに一致するときだけ通し、install が描かない unit は対象のバイナリを走らせないときだけ通す。各レビューで挙がった断りの形を全部、試験の据え物で固定する)。戻す道は S1b の後にしか要らないので、検め手は定義から S1b 以後であり、判断は手で辿る代わりに cargo の試験で守れる。命令は 262 行から 141 行に縮み、固定した退避の検め・状態の読み込み・検め・状態の和・止める・止めた後の検め・差し替えと展開・展開した後の検め・起こすの 1 本になった。やめる道は 1 本のまま、restart と default-active を start でなく restart で起こし(旧いバイナリで起きているものも替える。Claude 中 1)、default-enabled の enabled も確かめてから状態を消し(Codex 中 4)、差し替える前なら 1 を飛ばし(Claude 低 4)、各命令の ts を Ctrl-C から外し(Claude 低 6・低 7)、restart から外す命令を添えた(Claude 低 7)。状態の照会の失敗は、検めが性質を読めなければ断ることと、待つ間の `systemctl show` の失敗で止まることで扱う(Codex 中 3)。記録が無いときは記録が無いとだけ言う(Codex 低 5)。trap を固定した退避の検めの前に置き(Claude 低 5)、どのストアも 1 を答えた形に別の案内を出し(Claude 低 8)、既知の限界に今走っていない書き手(`uniqnode-*` でない unit、user の unit、cron)を足し(Claude 低 10)、「既知の限界(戻した後)」にやめる道で上げ直すときも書いた(Claude 中 1)。命令は S1b が検めを実装するまでは手順の仕様で、S1b の実装と一緒に確定する。S1c の本文と「裁定の後に扱う指摘」は操作者の裁定待ちのまま動かしていない。第 26 版(2026-10-01)。第 25 版への 2 つのレビューは、docs/mop/SYSTEMD.md の旧い名の unit へ戻す命令が 7 回のレビューで約 450 行に育ち、その複雑さそのものが危険だと揃って言った。そこで指摘ごとに枝を足すのをやめ、まれな非常の道として小さく、普通でないものには閉じる形に組み直した(命令は 447 行から 262 行へ): 道は止める前の門・止める・止めた後の門・ストアの検め・差し替え・起こす・確かめるの 1 本にし、やめる道もどの段でも同じ 1 つ(確かめた S1b 以後の検め手をデプロイし、旧い名を展開した後なら外して install を打ち直し、止めたものを起こして 1 つずつ 60 秒まで待って active と確かめてから状態を消す)にした。バイナリを時刻や inode で見分ける形、段ごとの案内、始まったときのバイナリで起こし直す枝は消した。止める前の門で、`uniqnode-*` の service の ExecStartPre・ExecStart・ExecStartPost が 4 つのバイナリと短い許しの一覧(vega の実物にある curl と nft、文書の例にある git)の他を走らせるもの(`/bin/sh -c` などの包み)と、4 つのバイナリを走らせるのに第 2 引数が `${UNIQNODE_DATA_DIR}` でないか `UNIQNODE_DATA_DIR` を持たないものを断り、ストアは `UNIQNODE_DATA_DIR` と既定のストアからだけ取る(unit の中のプロセスの argv からストアを拾う形と stores の記録はやめた)。読めない生きたプロセスは unit の中でも断る。ストアの道が改行などの制御文字を含めば、`$( )` が削る前に断る(値は jq の中で、`readlink -e` の出力は後ろにマークの文字を足して受ける)。状態は一時の配列へ読み終えてから入れ替え、読めなければ状態を消す案内を出さない。起こすものが記録に無ければ何も止めていないと言い、起こし直す unit の写しは門の直後に取り、外側の tee を `-i` にして待つ間に Ctrl-C を押さないよう書いた。この文書の「最終目標とのつながり」のコストと「S1b より前のバイナリへ戻す」もこれに合わせた。S1c の本文と「裁定の後に扱う指摘」は操作者の裁定待ちのまま動かしていない。第 25 版(2026-10-01)。第 24 版への Codex と Claude のレビューを取り込んだ。指摘は全部 docs/mop/SYSTEMD.md の旧い名の unit へ戻す命令と、この文書の「最終目標とのつながり」と「S1b より前のバイナリへ戻す」に当たる: やめるときの active の確かめを 1 つずつにし、全部が active のときだけ状態を消す(Codex 中 1)、`@default` の enable(字句どおりの `enabled` だけ)と稼働を default-enabled と default-active に分けて残し、やめるときは enable されていたものだけ enable し、動いていたものだけ起こす(Codex 中 2・Claude 低 3。install の `--no-start` のときも動いていたものを起こす)、`enable --now` と `start` の失敗を捕らえて 1 つずつの確かめと外す命令の案内まで進む(Codex 低 3)、止める前の門で unit の cgroup の中のプロセスのストアも残し、`UNIQNODE_DATA_DIR` を持たず `ExecStart` が 4 つのバイナリの unit は断る(Claude 中 1)、止める前にもストアの道を解いて照会する(Claude 低 1)、stores から外す命令を `LC_ALL=C grep -azvxF` にし、改行を含む道は手で外すよう言う(Claude 低 2)、差し替えの段の失敗でもバイナリを見分けて元へ戻す案内を出し、途中の写しを消すよう言う(Claude 低 4)、状態の和を止める前の門の後に書き、状態の無かった回の断りは状態のディレクトリを消すだけでよいと言う(Claude 低 5)、退避と同じ中身でも時刻が退避と同じなら元のバイナリとして元へ戻す(Claude 低 6)、止まる口に graph の viewer 7452・7454 と毎分の graph-pull の timer を足し、前の回が止めたものは止まったままと書く(Claude 低 7)、外す命令を記録へ追記する形で出す(Claude 低 8)。S1c の本文と「裁定の後に扱う指摘」は操作者の裁定待ちのまま動かしていない。第 24 版(2026-10-01)。第 23 版への Codex と Claude のレビューを取り込んだ。指摘は docs/mop/SYSTEMD.md の旧い名の unit へ戻す命令と、この文書の「最終目標とのつながり」と「S1b より前のバイナリへ戻す」に当たる: プロセスの門を読めないプロセスに対して閉じる形にした(exe を解けないプロセスは、消えた・ゾンビ・カーネルのスレッドと確かめたときだけ除き、他は pid と理由を言って断る。道に加えて inode でも比べ、別のマウントの名前空間のものも拾う。Codex 高 1・Claude 低 1)、一回走る service(`Type=oneshot` で `RemainAfterExit=no`)を起こし直す一覧に入れず、終わりを待つだけにした(Codex 中 2)、展開の後にやめる案内を、止めたものを起こして active と確かめてから状態を消す順にした(Codex 中 3・Claude 中 1)、unit の 2 つの一覧を別々に取って失敗を隠さない(Codex 中 4)、案内で S1b 以後のバイナリとして名を出すのはこの回に 0 か 3 を答えた検め手だけにした(Codex 低 5)、何かを止める前にも門を通し(unit の cgroup の中のものを除く)、差し替えの前に断ったときは、始まったときと同じバイナリで元の形へ戻す案内を出し、そのために `@default` の enable の状態を状態のディレクトリに残す(Claude 中 2)、前の回の門が残したストアと起きない unit を状態から外す命令を添える(Claude 低 2)、コストに vega の全部の Claude Code のセッションを閉じること・別のプロジェクトの MCP の設定が起こす共有でないバイナリの mcp・戻す間に止まる口と timer を足した(Claude 低 3)。S1c の本文と「裁定の後に扱う指摘」は操作者の裁定待ちのまま動かしていない。第 23 版(2026-10-01)。第 22 版への Codex と Claude のレビューを取り込んだ。指摘は全部 docs/mop/SYSTEMD.md の旧い名の unit へ戻す命令(と、その原則を書く「S1b より前のバイナリへ戻す」)に当たり、指摘ごとに直さず、次の原則で命令を組み直した: 命令が知る unit を全部止めた後に、共有のバイナリ・退避のバイナリ・検め手を走らせるプロセスが残れば差し替えない(Codex 高 2: 一覧に無いストアを開く mcp の Local と CLI、Codex 中 5: 前の回に戻した旧い serve。旧い serve・viewer・backup の timer も止め、走る旧い backup を待つ)、起こし直す unit を退避の隣の状態のディレクトリに和で残し、全部が active と確かめてから完了とする(Codex 中 4・Claude 中 1)、ストアの道を `readlink -e` と `[ -d ]` で確かめて `find -H` で照会する(Codex 高 1・Claude 中 2)、操作者が置いた検め手を先に使い、今のバイナリの写しは候補として 0 か 3 の答えを見てから採る(Codex 中 3・Claude 低 5・低 6)、`UNIQNODE_DATA_DIR` を D-Bus の文字列の配列から字句の一致で読み、hold-status をストアの持ち主として走らせ、sudo 自身の 1 を対応のマークと見ない(Codex 中 6・Claude 低 4)、外す命令の timer の案内を外す行が通るまで残す(Codex 低 7)、`@default` のインストールを drop-in か is-enabled で決める(Claude 低 3)。加えて CLI の形の段落の振り分けの行を `run` の match に改めた(Claude 低 7)。最終目標とのつながりのコストに、戻す前に vega の Claude Code の mcp の Local を閉じることを足した。S1c の本文と「裁定の後に扱う指摘」は操作者の裁定待ちのまま動かしていない。第 22 版(2026-10-01)。第 21 版への Codex と Claude のレビュー(Codex 高 1・Claude 中: 旧い名の unit へ戻す命令は、共有のバイナリを使う graph_a・graph_b を含む全部の書き手を止め、全部のストアの hold-status が 0 のときだけ差し替える、Codex 高 2: 保留を知る版と確かめたときだけ今のバイナリで起こし直す案内を出す、Codex 中 3: マークの不在と照会の誤りを分ける、Codex 中 4: 壊れたマークの release-hold にも再起動か umount・fsck・mount し直しの前提、Claude 中: 差し替えの後に打ち直せるよう、検め手を退避の外へ写す、Claude 中: CLI の形を main.rs の `uniqnode <command> <data_dir> [args]` に合わせて `uniqnode hold-status <dir>` と `uniqnode release-hold <dir>` へ改め、文書の字句と CLI の名を照らす repo_hygiene の試験を S1b に足す、Claude 中: S1b の戻し方の再起動が手で起こした llama-server を止めるコストと OOMScoreAdjust の案、Codex 低 7・Claude 低: 命令ごとの開き方の表に hold-status と release-hold、その完了条件の拡げ、Claude 低: SYSTEMD.md の終了コード 1・2 の案内と外す命令の旧い timer の trap、Claude 低: 旧いバイナリへ落ちる他の道)を取り込んだ。S1c の本文と「裁定の後に扱う指摘」は操作者の裁定待ちのまま動かしていない。第 21 版(2026-10-01)。2026-10-01T00:01:28Z の操作者の規則(どの計画も、手元の GPU で lamalium を毎日の実務に使うという最終目標とのつながりを書く)に従い「最終目標とのつながり」を足した。第 20 版への Codex と Claude のレビュー(Codex 高 1: docs/mop/SYSTEMD.md の旧い名の unit へ戻す命令は、バイナリを差し替える前に新しいバイナリの `store hold-status` で `open-marker` を検め、保留なら起こさない。そのための `store hold-status` を S1b に足し、S1b より前のバイナリへ戻すと保留を素通りすることとその規則を「S1b より前のバイナリへ戻す」に書いた、Claude 低 7: SYSTEMD.md の外す命令が固定の壊れで止まるとき、旧い timer を戻す命令を言う)を取り込んだ。S1c は範囲が操作者の裁定待ちなので設計の本文を動かさず、S1c だけに当たる指摘(Codex 中 2〜5・低 6、Claude 中 4・低 1 ほか)は「backup の写し元の検め」の頭の「裁定の後に扱う指摘」に並べた。第 20 版(2026-10-01)。第 19 版への Codex と Claude のレビュー(Codex 高 1・Claude 高 2: backup の公開を、写し先の世代のディレクトリを完成させてから `current` の symlink を 1 回の rename で切り替える形へ、Codex 高 2・Claude 中 3: 写し先のロックを backup の全体で持つ、Claude 高 1: 開き終えるまでは境界を答えず `opening` と答え、写し先より短い reflog の境界は断る、Codex 中 3: 閉じる要求で新しい外側の書き込みの番を閉め、入れ子だけを通す、Codex 中 4・Claude 低 5: 同じ pid・nonce の `NoSpace` のマークも認める、Codex 中 5・中 6: docs/mop/SYSTEMD.md の戻す命令の unit の不在と外す命令の固定の検め、Claude 中 4: S1 を S1a・S1b・S1c に分けて段ごとのゲート、低 6〜13: hard link の条件、stage の片付け、照会の相手の `SO_PEERCRED`、境界の別の `Mutex`、accept の起こし方、マークの読み直し、開く途中の RAII、uid の試験の debug の口、低 14: 直す文書に SYSTEMD.md の表)を取り込んだ。第 19 版(2026-10-01)。第 18 版への Codex と Claude のレビュー(Codex 高 1・Claude 中 3: 書き込みの途中の旗を入れ子と早い戻りとパニックに耐える数え値と RAII の番へ、Codex 高 2・高 3・中 5・Claude 中 2・低 11: backup を、ロックの持ち主が答える永続化済みの境界までの写しと、写し先の tmp/ での段取り・検め・公開の後の削除へ組み直し、ロックの socket に accept の輪と照会の期限、マークに開くたびの nonce、Codex 中 4: 2 度目のシグナルを受ける輪を終わり方から分ける、低 9: GC の競合の試験の 2 つの停止点と期待値、Claude 高 1: 開くことの失敗を手綱に記録する、中 5: install の断りの完了条件、低 10: 終わり方の 2 度呼び)を取り込んだ。第 18 版(2026-10-01)。第 17 版への Codex と Claude のレビュー(Codex 高 1: GC の D の packs/ の sync をストアのロックの中で行い、終わり方と排他にする、Codex 中 2〜4・低 6: 旧い名の unit を外す命令の backup の待ち・退避の対象・退避先の一意・パイプラインの失敗、Claude 中 1: 読むだけの走査の Drop はマークを書かない、中 2: CLI のシグナルは共有の小さな手綱で閉じる、中 3: serve のログがデータのディレクトリの祖先を作る、中 4: 保留の写し元を backup が写さない、中 5: vega で共有するバイナリと旧い名の unit、低 5: シグナルで閉じたときの終了コード、低 6: 開く途中のシグナル、低 8: 外す命令の字句の試験)を取り込んだ。第 17 版(2026-10-01)。第 14 版(9d04834)への Claude のレビュー(高 1: 保留で開いた serve が sync していない
レコードを複製の口でピアへ渡す、中 1: 開いた後の抜け道とシグナル、中 2: 既存の試験との食い違いと Drop、中 3: 命令ごとの
開き方、中 4: GC の D のディレクトリの sync、中 5: 旧い名の unit からの移行を本番への反映の前提に、低 3〜8)を、
第 16 版に照らし直して取り込んだ。第 16 版(2026-10-01)。第 15 版(3162e7f)への vega の Codex の再レビュー(高なし、中: ストアの障害でない
CLI の誤りでの終わりも無事な終わり方を通す)を取り込んだ。第 15 版(2026-10-01)。第 14 版(9d04834)への vega の Codex の再レビュー(高なし、中: CLI の sync の
差分なしの抜け道)を取り込んだ。第 14 版(2026-10-01)。第 13 版(2e312d3)への vega の Codex の再レビュー(高なし、中 1: 鍵が未確定の
初期化の失敗は保留で開けない、中 2: 明示的な sync の入口で 503、低: 検めを通らないマークの完了条件)を
取り込んだ。第 13 版(2026-10-01)。第 12 版(3641dc8)への vega の Codex の再レビュー(高: `Running` を
recover・開くときの sync より前に書く、中: GC の A も書けない状態を見る、低: NoSpace の試験の期待値を
読み直したマークで分ける)を取り込んだ。第 12 版(2026-10-01)。第 11 版(48099d2)への vega の Codex の再レビュー(高なし、中 1: 検めを通らないマークは
再起動でも戻らない、中 2: MCP の Local の exec による差し替え、低: NoSpace のマークの更新の失敗の 3 通り)を
取り込んだ。第 11 版(2026-10-01)。第 10 版(b4f026c)への vega の Codex の再レビュー(高なし、中 2: マークの完全性、
書けない状態で開く道の読み出し)を取り込んだ。第 9 版(98e4b0c)への vega の Codex の再レビュー(高 1: shutdown の順、
高 2: ログの確認は再開の根拠にならない、中: NoSpace の戻し方の矛盾)を取り込んだ。第 8 版(601ae81)への vega の Codex の再レビュー(高 1・2: マークの置き方を
「先に置き、無事な終わり方でだけ外す」へ、中: query の開始後の失敗と非同期)を取り込んだ。第 7 版(b398d42)への vega の Codex の再レビュー(高 1: install の再実行、
高 2: マークを残せない経路、中: query の保存、低: 完了条件の食い違い)を取り込んだ。第 6 版(e34d81d)への vega の Codex の再レビュー(高: install が作る親)と、
crystal の Claude の第 3 版へのレビュー(中 1: 再起動で Io の状態が消える、中 2: query のキャッシュ、低)を
取り込んだ。第 5 版(3152f68)への vega の Codex の再レビュー(高 2: 祖先の sync の例外、
再開時に採用するレコードの中身の sync。中: 鍵の tmp の権限)と Claude のレビュー(中 1・低 4〜7)を
取り込んだ。第 4 版(8d55129)への vega の Codex の再レビュー(高 1: データのディレクトリの
親と祖先の sync、高 2: node_key の中身の sync)を取り込んだ。第 1 版(a9eba65)への Claude のレビュー(高 1・中 4・低 4)、FEED 第 3 版の
再レビューの Claude B・C、FEED 第 4 版の再確認の Claude N-3・N-4、第 2 版(e7c6b61)への Codex の
レビュー(高 1・2、中 3〜5、低 6・7)、第 3 版(c1067dc)への vega の Codex の再レビュー(高 2 の残り、中 5)と
crystal の Codex の低 3 つを取り込んだ。次は Codex の再レビュー。
出所は lamalium の健全性点検(2026-09-30)の項目 10。FEED 第 2 版の再レビューで、Codex(H1a・H1b)と
Claude(N1)が独立に見つけた。[docs/plan/FEED.md](#fa8de6f9-59f8-4512-a815-9f41d305db15) の
「失敗の境界」は、ストア全体の規則としてこの文書を前提にする。FEED より先に、単独で入れる。

## 最終目標とのつながり

最終目標は、手元の GPU で動く lamalium を毎日の実務に使うことである(2026-10-01T00:01:28Z の操作者の規則)。

- 支える日々の仕事: lamalium のエージェントが uniqnode_put で覚え書きを uniqnode に保存し(読み口 7441 の
  `--agent-writable lamalium-notes`)、後のタスクで uniqnode_search で引くこと。vega の Claude Code の MCP も
  主の口 7440 から同じストアへ書く。FEED の F2(lamalium の文書の毎時の取り込み)もこの文書の S1 を前提にする。
  F2 は日々の仕事に直に効く(lamalium の文書が毎時検索に出る)ので、S1 の本番への反映が F2 の他の前提より後に
  なると、F2 もその分遅れる(下のコストの「大きさ」)。
- 今との差: 今は、ディスクが満ちる(ENOSPC)か I/O の誤りが 1 度出ると、その後に 200 を返した保存が次の
  serve の起動で黙って消えうる(欠陥 1〜3)。lamalium から見ると「保存できた」と答えた覚え書きが後で検索に
  出ない。S1 の後は、誤りの後の保存は 503 と理由で断られ(エージェントにも操作者にも見える)、応答済みの
  保存は消えず、検索と読み出しは続く。ただし平常の日には何も変わらない。得るのは滅多に起きない障害の
  ときの保険と、FEED の前提を満たすことで、毎日の使い勝手が良くなる変更ではない。
- コスト:
  - 大きさ: S1a M、S1b L、S1c M(S1c の範囲は操作者の裁定待ち。B なら backup がマークを読むだけの小さな段に
    縮み、C なら無くなる)、S1d L(戻す前の検め。第 28 版で S1b から分けた。本番への反映の前に入る)。設計の版を 31 重ねたとおり、中身は細かく、実装とレビューに日数がかかる。
    S1a は main に入っている(今の挙動は SPEC §5.3 と「段取り」の S1a の行が指す文書)。S1b はまだ
    実装していない(2026-10-01 に node/src を grep で確かめた。`open-marker` も `hold-status` も無い)。S1d の `--stage stopped` は S1b のマークと hold-status の判定の上に作るので、S1d は S1b の後に始まる(「段取り」)。
    S1d は、S1b を入れた後に S1b より前のバイナリへ戻すまれな非常の道だけを守り、平常の日の保存と検索には
    関わらない。それでも今の段取りでは本番への反映のゲートに入っている。S1d は S1c とその裁定・API_AUTH の A4 と
    並べて進められるので、S1 の本番への反映と、S1 を前提にする FEED の F2(lamalium の文書の毎時の取り込み。日々の
    仕事に直に効く)が遅れるのは、S1d の日数(L)そのものではなく、S1d が S1a〜S1c・S1c の裁定・API_AUTH の A4 の
    うち最後に揃うものより後に終わる分だけである(第 30 版。第 29 版への Claude のレビューの中 2)。ありそうな形は、
    S1d(L)も S1c(M。裁定が C なら無くなり、B なら縮む)も S1b の後に始まるので S1d が最後に終わり、遅れはおよそ
    L と M の差、裁定が C なら L の全部である。案 1 では反映の直後の受け入れの確かめもそれに加わる(第 31 版。第 30 版
    への Claude のレビューの低 2)。S1d をゲートから外す案は「操作者への問い」に置いた(裁定待ち。決めていない)。
  - 日々の運用に持ち込むコスト(S1b): 同じブートの中で serve が SIGKILL・OOM・異常終了で落ちると、ホストを
    再起動するまで保存が 503 になる(方針 5 のコスト)。lamalium の保存はその間止まる(検索は答える)。
    systemd の stop・restart は ExecStop と SIGTERM で無事に終わるので、平常の更新では起きない。
  - 戻し方の重さ(第 21 版への Codex と Claude のレビューの Claude 中): vega の 3 つの llama-server(8082 の
    gpt-oss-120b、8083 の bge-m3、8084 の bge-reranker)は利用者の端末の session scope の下で手で起こしたもので、
    systemd の unit ではない(docs/analysis/20261001-vega-llm-processes.md の「プロセス」)。そのため、保留を
    解くためのホストの再起動は、lamalium の LLM(8082)と uniqnode の埋め込み・rerank(8083・8084)も止め、
    手で起こし直すまで戻らない(gpt-oss-120b の読み込みは 63 GB がページキャッシュに在って 39 秒、無ければ
    もっとかかる)。その間、lamalium は推論できず、uniqnode の検索は BM25 だけ・元の順位に落ちる。docs/plan/LLM_UNITS.md
    で unit になるまではこの重さが続く。代わりの umount・fsck・mount し直しも、ストアは /work2 に在り、
    llama-server のバイナリとモデル(/work2/llm)と作業ディレクトリも同じファイルシステムなので、それらを
    止めないと umount できず、同じだけ重い。OOM の側では、vega でいちばん大きいのは 66.5 GiB の
    gpt-oss-120b(oom_score_adj は 0)で、OOM killer はふつうそれを選ぶが、serve が選ばれると保留に入る。
    案: system の serve の unit に `OOMScoreAdjust=-500` を置き、OOM のときに serve が後回しになるようにする
    (負の値は system の unit でだけ効く。user の unit には置かない)。入れるかは S1b の unit の変更と一緒に
    操作者が決める。S1b より前のバイナリへ戻す命令(docs/mop/SYSTEMD.md)は、共有のバイナリを走らせる
    プロセスが unit の外に残る間は断る(第 22 版への Codex と Claude のレビュー)。mcp の Local は uniqnode の
    作業ツリーの設定の下で Claude Code のセッションのたびに 1 つ起きるので、vega のそのセッションを全部閉じてから
    打つ(その間、どのセッションからも uniqnode を引けない)。別のプロジェクトの MCP の設定が、`--serve-url` の
    無い target/debug/uniqnode mcp を本番のストアへ起こしていることもある。共有のバイナリでないので門を素通り
    するが、ストアのロックを持つので、検めの hold-status が 1 を返すか、差し替えの後に旧い serve が起きない。
    これも閉じるものに数える(第 23 版への Codex と Claude のレビューの Claude 低 3)。戻す間は、主の口 7440・
    読み口 7441・viewer 7450、graph の口 7442〜7445(lamalium-plan)、graph の viewer 7452・7454、毎分の graph-pull の
    timer と backup の timer が止まり、命令が止めた後に断ったときは、直して打ち直しが通るか、やめる手順を打ち
    終えるまで止まったままである。止める前に断った回は何も止めないが、前の回が止めたものは止まったままである
    (第 24 版への Codex と Claude のレビューの Claude 低 7)。命令の検め(第 27 版から
    `uniqnode legacy-rollback-preflight`。第 28 版で実装を S1d に分けたので、検め手は S1d 以後のビルド)は普通でないもの(install の描くものと性質が
    1 つでも違う unit、install が描かない unit で Exec* の道が許しの一覧(vega では /usr/bin/curl だけ)に無いもの、
    実行ファイルを読めない生きたプロセス、相対か symlink を含むか制御文字を含むストアの道)を扱わずにわざと断る。
    断りは操作者が手で直して(install を打ち直して描き直すなど)打ち直すので、その分の手間がコストに加わる。
    docs/mop/SYSTEMD.md の例の ingest-git の unit をインストールした機械では、許しの一覧に git を足すコードの変更が要る。
    この検めは S1d(L)として S1b と別に実装とレビューの日数がかかり、本番への反映はそれを待つ(今の段取り。
    外す案は「操作者への問い」)。操作者の sudo の依頼が 2 つ増える: S1d を始める前の /etc/wireguard/wg1.conf の鍵の
    確かめ(読むだけ。第 31 版)と、本番への反映の直後の受け入れの確かめ(`--stage running` を読むだけで打つ。第 31 版で
    S1d を main に入れる条件から分けた。受け入れが 1 なら、直して再インストールするまで検め付きの戻す道は無い)。その確かめの
    間は、vega の Claude Code のセッションを全部閉じておく(第 30 版。第 29 版への Claude のレビューの中 1): セッションごとに共有のバイナリの `uniqnode mcp` が unit の外(利用者の session scope)で走り
    (2026-10-01 に `ps` と /proc/<pid>/cgroup で確かめた。`--serve-url` の Forward も共有のバイナリを走らせる)、
    `--stage running` はそれを断るので、閉じなければ平常の vega では 0 にならない。閉じる間(打って記録を読むまで
    の数分)は、どのセッションからも uniqnode を引けず、vega の作業のセッションは止まり、後で開き直す手間が
    1 度かかる。vega の serve は install が `--after` から描いた `Wants=wg-quick@wg1.service` を持つ(2026-10-01 に
    `systemctl show -p Wants` で確かめた)。第 29 版はこれに戻す前の `systemctl mask --runtime` を求めたが、mask は
    走っている unit を止めず、`Requires=` の先なら親を起こせなくし、再起動で外れ、やめるときの unmask の案内も
    漏れた(第 29 版への Codex のレビューの高 1・中 5・低 7、Claude のレビューの低 2)。第 30 版は mask をやめ、
    wg-quick@wg1.service を検めのコードの定数の「安全と確かめた依存の先」の一覧に載せて、走ったまま通す(方針 5 の
    「起こす依存の先」)。他の `uniqnode-*` でない起こす依存の先は、標準の基盤の依存の先の名の一覧(sysinit.target・
    network-online.target・slice など、vega の実物から取った名。第 31 版で型による除外から改めた)の項目と形が
    一致しなければ断り、直し方はその依存の無い形での install の打ち直しだけである。vega には unattended-upgrades が
    入っていて、wireguard-tools の更新で wg1 の形が変わると、戻したいそのときに検めが断りうる(第 31 版。直し方とその
    コストは方針 5 の「更新による断り」)。得るのは、戻す命令のレビューのたびに端の形を足す回り道(第 21〜28 版)を、
    シェルの分岐でなく試験の据え物で詰める形に移すことで、命令の判断はシェルでなく試験の通ったコードに寄る。
    ただし数えの漏れは第 28 版の後もレビューで見つかっていて(第 29 版の読み込み済みの一覧の戻しと全部の `*.conf`、第 30 版の起こす依存の先、第 31 版の型だけで通した target)、
    据え物が systemd の形をどこまで覆うかは、S1d の実装と実物の据え物とレビューで確かめるまで言い切れない。
    やめるときの案内は、どの段でも S1d 以後のバイナリをデプロイして止めたものを起こし直す 1 つの手順である。
    戻す命令が使われるのは S1b を入れた後に S1b より前へ戻すまれな非常のときだけで、平常の日の lamalium の保存と
    検索には関わらない。
  - 操作者の作業: 本番へ入れる前に、vega で旧い名の unit から `@default` へ移す sudo の 1 ブロック
    (API_AUTH の A2 と共通で、1 回で両方の前提を満たす)と、S1 が揃った後の install の打ち直しの 1 ブロック。
  - 止まる間: 移行の間(外してから再インストールするまで。ビルドを先に済ませれば数分)、主の口 7440・読み口 7441・
    viewer 7450 が止まり、lamalium の保存と検索が失敗する。本番への反映の install でも、serve の起こし直しと
    索引の事前構築(本番の規模で 10 秒ほど)の間止まる。
  - 本番への反映は S1a〜S1c と S1d が揃ってから 1 回と決めている(「段取り」。S1d は main に入っていればよく、vega での
    受け入れの確かめはその反映の直後に打つ。第 31 版)ので、S1c の裁定が出るまで反映の
    時期も決まらない。S1d をこのゲートに残すかは「操作者への問い」の裁定待ちで、それまでは今の段取りのまま置く。

## 欠陥(今のコードの事実)

`append_record`(node/src/store.rs の 208 行付近)は、ファイルを append で開いて
`[len][crc][payload]` を `write_all` し、`sync_data` する。どこかで誤りが出ても、何も戻さずに
`Err` を返す。呼び手は 3 つ: `put_object`(pack、917 行付近)、`append_own_record`(自分の ref・
pin・保持表明、1198 行付近)、`ingest_ref_record`(複製の受け側、879 行付近)。GC は
`append_record` を呼ばず、gc.rs の PackWriter がロックの外で tmp/ に新 pack を書く。

1. reflog の尻切れ: `write_all` が途中で失敗すると(ENOSPC が典型)、reflog の末尾に尻切れの
   レコードが残る。呼び手は 500 を返すが、ストアは次の要求で追記を続け、次のレコードは尻切れの
   後ろに書かれて 200 が返る。再起動すると、再生(store.rs の 723 行付近)は最初の壊れた
   レコードで切り、`set_len` で切り詰める。尻切れの後ろの応答済みの書き込みが全部消える。
2. reflog の sync だけの失敗: 完全なレコードがディスクに残ったまま、メモリの seq は進まない。
   次の自分のレコードは同じ seq を使う。再生では先の(応答していない)方が適用され、後の
   応答済みの方は `AlreadyKnown` として黙って捨てられる(776 行付近)。尻切れが無くても失われる。
   `export_ref_records` はディスクから読むので、両方がピアに流れ、ピアでも同じく捨てられる。
3. pack: 1 と同じく尻切れが残る。加えて `active_pack_length` は追記の成功の後にしか進まない
   (918 行付近)ので、次の `put_object` は実際には尻切れの後ろ(O_APPEND なのでファイルの本当の
   末尾)に書かれるのに、索引には古い長さからの offset を記録する。sync だけが失敗した場合も
   同じずれが起きる。`get_object` は ID を検めないので、同じプロセスの中でそのオブジェクトを
   読むと、黙って別のバイトが返る(Corruption で止まるのは gc の compact だけで、fsck は不一致を
   報告の errors に積む)。
4. MANIFEST: `seal_active_pack`(932 行付近)は `sealed_packs` に番号を足してから
   `write_manifest()?` を呼び、失敗しても取り消さない。
5. GC の確定(`gc_commit`、1043 行付近): C-2 の rename そのものが失敗すれば C-3 には進まないが、
   C-2 の rename の後のディレクトリの sync か、C-3 の `write_manifest` が失敗すると、メモリだけが
   途中まで変わる(C-3 では `sealed_packs` が対象を外して新 pack を足した姿、`active_pack_number` は rename 済みの新 pack の番号、
   `active_pack_length` は 0 のまま)。次の `put_object` は中身の入った新 pack の後ろに追記しつつ、
   offset 0 からの位置を索引に記録する(3 と同じ)。後で封印の MANIFEST が成功すると、対象の pack を
   外した MANIFEST が永続し、再起動で対象の pack が残骸として消され、その間に「既に在る」として
   ref を張られたオブジェクトが失われる。ENOSPC の最中に gc を回すのは典型的な運用なので、現実に
   踏む道である。
6. `atomic_write`(398 行付近)の tmp 名は `tmp/write-<pid>` の 1 つだけで、GC の参照表の書き込み
   (gc.rs の 279・712 行付近。ロックの外)と、ロックの中の MANIFEST の書き込みが同時に走ると、
   同じ tmp に 2 つの fd から書きうる。MANIFEST が参照表と混ざれば、次の起動が Corruption で開けない。
7. 新しいセグメントの名前: `append_record` は `create(true)` で新しい pack・reflog のファイルを作り
   うるが、ファイルの `sync_data` だけで親ディレクトリを sync しない。ファイルの sync だけでは
   ディレクトリの項目(名前)の永続は保証されず、ホストが落ちると、応答済みのレコードを持つ
   新しいセグメントが丸ごと見えなくなりうる(Codex 高 2。SPEC §5 の永続の保証に関わる)。
8. `atomic_write` の rename の後のディレクトリの sync が失敗した場合、MANIFEST は既に新しい中身に
   なっているかもしれない(rename はファイルシステムに届いていて、永続だけが不明)。したがって
   MANIFEST の失敗は「前の MANIFEST のまま」とは限らない(Codex 中 3)。
9. fsync の失敗の意味: Linux は fsync に失敗した dirty page を clean とマークして捨てることがあり、次の
   fsync は成功を返しうる(fsyncgate)。後の sync の成功は、前の書き込みの永続を保証しない。
   page cache はプロセスの再起動では消えないので、EIO のときは serve の再起動でも末尾の健全さは
   言えない。ENOSPC・EDQUOT は write でも sync でも返りうる(fsync(2))。

## 方針

ストアの持続的な書き込み(reflog と pack の追記、MANIFEST、GC の確定)の I/O の誤りが 1 度でも
出たら、そのプロセスではもう書かない。応答済みの書き込みを守る確実な方法は、「壊れているかも
しれない末尾の後ろに書かない」ことである。

1. `append_record` は、書く前のファイル長を開いたハンドルの fstat(`file.metadata().len()`)で読む
   (メモリの数え値は使わない。reflog には数え値が無い。Claude C)。pack では、読んだ長さが
   `active_pack_length` と違えば、書かずに書けない状態に入る(3 のずれの検算)。`write_all` か
   `sync_data` が誤りを返したら、`set_len(前の長さ)` と `sync_all` を 1 度だけ試み、結果に関わらず
   元の誤りを原因として 2 の状態に記録する(要求へ返すのは 2 の `WritesDisabled`)。切り詰めは再起動の再生を
   軽くするための best-effort であり、正しさは 2 が持つ。
1a. `append_record` が新しいファイルを作ったとき(開く前に在るかを見るか、開いた後の長さが 0 の
   とき)は、最初の追記の sync の後に親ディレクトリも sync し、その成功までを追記の成功とする
   (Codex 高 2)。加えて、ストアを開くときは、書き込みを受け付ける前に packs/・reflog/ とデータの
   ディレクトリ自身を sync する(recover が採用したセグメントの名前を、最初の応答より前に永続させる)。
   ファイルの sync の後・親の sync の前にプロセスが落ち、同じホストで起こし直して追記を続ける形でも、
   名前が永続しないまま応答することが無くなる(第 3 版への Codex の再レビューの高)。開くときの
   sync の失敗は、開くことの失敗として扱う(serve は起動に失敗して理由を言う)。
   開くときに sync するものの全体は次のとおりで、「既に在る」ことを理由に省かない(第 4 版への
   Codex の再レビューの高 1・2):
   - `node_key` の中身(`sync_all`)。新しく作るときは、今の `std::fs::write` をやめ、tmp/ に書いて
     `sync_all` してから rename し、データのディレクトリを sync する。tmp は `create_new(true)` と
     `mode(0o600)` で作り、中身を書くのはその後にする(umask に依らず、秘密鍵が一瞬も他の利用者に
     読めない。第 5 版への Codex の再レビューの中)。途中で落ちても、短い鍵が
     `node_key` の名前で残ることは無い(残るのは tmp/ の残骸で、次に開くとき消す)。鍵が失われると
     同じノードとして署名を続けられないので、pack と同じ重さで守る。鍵が確定していない(`node_key`
     がまだ無い)ストアは、ノード ID を決められないので書けない道(保留)でも開けない。`Running` を
     書いた後に鍵の作成が失敗したら、開くことは失敗し、同じブートの再試行も開くことを断る(保留で
     起きる保証の外)。案内は、ストアを置いたファイルシステムを点検した後に release-hold でマークを
     `Clean` にして開き直す(鍵が無いので新しい鍵を作る。まだ何も応答していないので失うものは
     無い)とする(第 13 版への Codex の再レビューの中 1)。
   - recover が採用した pack と reflog のファイルの中身(`sync_data`)。対象は、封印済みとして
     MANIFEST に載っている pack を除く全部(アクティブの pack と reflog の全セグメント)。write_all の
     後・sync の前にプロセスが落ちると、完全なレコードが page cache にだけ在る形で再開し、recover が
     それを採用する。そのまま同じオブジェクトの再送を「既に在る」として 200 にしたり、それを指す ref を
     書いたりすると、後の電源断で応答済みのものが消える(第 5 版への Codex の再レビューの高 2)。
   - packs/・reflog/・データのディレクトリ自身・データのディレクトリの親。祖先を作る道は無くす:
     `Store::open` の `create_dir_all` をやめ、データのディレクトリだけを `mkdir` で作る(親が無ければ
     理由を言って断る)。データのディレクトリの親自身の名前と、根からそこまでの経路は、既に在って
     永続しているものとし、この前提を文書と誤りの文に書く。ログを開く道も同じ規則に揃える(第 17 版への
     Claude のレビューの中 3): 今の serve は `Store::open` より前に `start_logging` を呼び(main.rs の 1897 行
     付近)、log.rs の `Destination::open`(180 行付近)が `create_dir_all` で `<dir>/logs` とその祖先を sync
     せずに作るので、親の無い道を渡すとデータのディレクトリが先にでき、上の「親が無ければ断る」が効かない。
     そこで、ストアを開く命令(serve・書く CLI・MCP の Local)は、データのディレクトリの検め(親が在るか)と
     `mkdir` を `start_logging` より前に行い、断るときは標準エラー(system の unit なら journal)にだけ
     理由を言う。log.rs は `create_dir_all` をやめ、既定の `<dir>/logs` は `mkdir` だけで作る(`--log` で
     渡した道は、親が在ることを求め、無ければログをファイルに残せない旨を言って標準エラーだけで続ける。
     今の失敗の扱いと同じ)。試験は、親の無い道を渡した serve が理由を言って終わり、データのディレクトリも
     `logs/` も作られないことを見る。install も同じ規則に揃える: 今の
     install.rs(2171 行付近)の `create_dir_all` をやめ、足りない経路の要素を上から 1 つずつ `mkdir`
     する。その後、作ったかどうかに依らず、データのディレクトリから根までの全ての要素について、
     その名前を持つディレクトリを下から順に sync する(system の install は root で走るので全て開ける。
     user 単位の install は利用者の権限で走るので、読めない祖先があると開けない。そのときは飛ばさず、
     その祖先の道と理由を言って install の失敗にする。serve の開く道の「親を開けなければ開くことの
     失敗」と同じ規則で、インストールした後に serve が同じ理由で起きない形を先に言う。第 14 版への Claude の
     レビューの低 8)。前の install が `mkdir` の後・親の sync の前で中断していても、再実行で
     「既に在る」要素の名前まで永続させる。install は serve を起こす前にこれを済ませるので、serve が
     開く時点で親の名前まで永続している(第 6 版・第 7 版への Codex の再レビューの高)。親を開けない(読めない)なら sync できないので、開くことの失敗にする(第 5 版への
     Codex の再レビューの高 1。「読めない祖先は飛ばす」は撤回した: 読めなくても書けて辿れる
     ディレクトリの下には名前を作れるので、飛ばす根拠にならない)。
   順は、recover の削除・切り詰め → 上の中身と名前の sync → 書き込みの受け付け(FEED の起動時の
   前進も含む)とする(Claude 低 7)。方針 5 のマークを含めた書ける道の全体の順は、データのディレクトリの
   `mkdir`(無ければ。マークの置き場で、ロックの名も正規化した道から作るので先に要る)→ ストアのロック →
   マークを読む → `Running` を書く → packs/・reflog/・tmp/ の `mkdir` → tmp/ の片付け → `node_key` の
   読み込みか作成 → recover → 上の sync → 書き込みの受け付け、とする。今の `Store::open`(store.rs の
   474〜488 行付近)は packs/・reflog/・tmp/ の `create_dir_all` をロックより前に、tmp/ の片付けを
   ロックの直後に行うが、どちらもストアを変える操作なので `Running` の後へ移す(第 14 版への Claude の
   レビューの低 6)。
   試験は、初めて作るストアで、ディレクトリと鍵を作った後・sync の前に落として起こし直す形、
   pack の write_all の後・sync の前に落として起こし直し、同じオブジェクトを再送する形(再送の 200 より
   前に sync が済んでいることを数える口で見る)、親が読めない(0333)ときに開くことが理由を言って
   失敗する形、開くたびに上の全部が sync されることを数える形を置く。
2. ストアに `write_failure: Option<WriteFailure>` を持たせる。`WriteFailure` は `{reason: String,
   op: Write | Sync | DirSync | Manifest | GcCommit | LengthMismatch, errno, cleanup: Ok | Failed | NotTried,
   kind: NoSpace | Io, since: unix 秒}`。kind が NoSpace になるのは、op が Write で errno が ENOSPC か
   EDQUOT、かつ切り詰めとその sync が成功した場合だけである。sync の段の誤り(errno が ENOSPC でも)、
   切り詰めの失敗、ディレクトリの sync・MANIFEST・GC の確定の誤りは、すべて Io とする。sync の段の
   ENOSPC は、書いたページが捨てられた可能性があり、単なる空き不足とは扱えない(Codex 高 1)。
   次のどれかが誤りを返したら、そこに入れる:
   - `append_record` の、ファイルを開いた後の誤り(0 バイトで返った write の誤りも含める。
     ENOSPC は続くことが多く、区別しても得が無い)と、1a のディレクトリの sync。開くこと自体の誤りは、1 バイトも書いて
     いないので入れない(EMFILE のような一時的な誤りで書けなくならないように。Claude C)。
   - GC の D の最後の packs/ のディレクトリの sync(下の 3 の D の項)。
   - `write_manifest`。包みは `atomic_write` ではなく `write_manifest` に掛ける(`atomic_write` は gc の
     参照表(gc.rs の 298 行付近)と backup の MANIFEST(backup.rs の 280 行付近)も書き、それらは
     ストアの持続的な書き込みではない。crystal の Claude 低)。
   - `gc_commit` の C-1 より後の全ての誤り(rename・ディレクトリの sync・MANIFEST)。
   書けない状態に入れたその要求自身にも、元の誤りではなく `WritesDisabled`(元の原因を reason と op と
   errno に持つ)を返す。最初の失敗の応答から 503 と案内が届き、送り手と FEED の「書けない 503 なら
   操作者に上げる」がその 1 回目から働く(第 3 版への Codex の再レビューの中 5)。
   以後、ストアの全ての書き込みの入口(`put_object`・`append_own_record`・`ingest_ref_record`・
   pack の封印・`write_manifest`・`gc_try_begin`・`gc_commit`)は、先頭で `write_failure` を見て、
   `StoreError::WritesDisabled` を返す。GC の A と C は、それぞれロックを取り直した直後(`references_since` より前)にも
   見る(A も gc.rs でロックを取り直して `references_since` を呼ぶ。第 12 版への Codex の再レビューの
   中。切り詰めに失敗した尻切れが残っていると、先に Corruption で落ちて理由を取り違えるため。
   Claude 低 4)。3 の fstat の検算の食い違いは、op が LengthMismatch、errno が無し、kind が Io とする
   (Claude 低 6)。
   rendition の GET(`GET /v1/objects/{id}/rendition/{別名}`。写しが無ければ作って `put_object` と
   `set_ref` をする。rendition.rs の 617 行付近)も書き込みの入口に含める。その誤りは
   `RenditionError::Store` を 500 にせず `store_error_response` に回す。書けない間は、作った写しを
   保存せずにそのまま返す(読み出しを続けるという約束を、未生成の写しの閲覧でも守る。Claude 中 1)。
   `POST /v1/query` が取ってきたオブジェクトをストアに置く道(query.rs の 472 行付近)は、置けなければ
   答えの本文を渡せない(`QueryAnswer::Object` は取得元だけを持ち、応答は常に `stored: true` を言う)。
   そこで書けない間は、手元に無いオブジェクトを取りに行く query を `WritesDisabled` の 503 で断る。
   手元に在るものを答える query と検索は続ける(crystal の Claude 中 2、第 7 版への Codex の再レビューの
   中。保存したと偽らない)。query の途中で書けない状態になった形(取得中に別の要求が立てた、
   query 自身の保存が最初の失敗だった)も扱う: 今の peer worker(query.rs の 472 行付近)は保存の誤りを
   `Err(())` に潰してピアの沈黙として扱い、HTTP は 200 を返す。これを改め、query の終わりの状態に
   `WriteFailure` を持たせ、保存に失敗したら再試行をやめて待つ側へ知らせる。`wait:true` は 503 と
   案内を返し、`wait:false` は後の状態の取得(api.rs の 2127 行付近)が失敗の理由と案内を返す(第 8 版
   への Codex の再レビューの中)。`POST /v1/admin/gc` は 503、`uniqnode gc` は終了コード 1 で
   断る。読み出しは続ける。
3. 順を「ディスクが先、メモリが後」にそろえる:
   - `seal_active_pack` は、番号を足した `sealed_packs` の写しで MANIFEST を書き、成功してから
     メモリの `sealed_packs` と `active_pack_number` を進める。
   - `gc_commit` の C-3 も写しで MANIFEST を書き、成功してからメモリの `sealed_packs` を書き換える。
     C-2 の後に C-3 が失敗したら、2 により書けない状態に入る。MANIFEST が新 pack を含むかは結果不明
     である(rename の前の失敗なら含まず、rename の後のディレクトリの sync の失敗なら含みうる。欠陥 8 と
     4 と同じ扱い)。どちらでも次の起動の recover が、その時の MANIFEST を正として決める。書けない
     状態の間も、起動し直した後も、MANIFEST に載っている古い pack は消さない(D は C-3 の成功の後に
     しか走らない)。
     `active_pack_number` を新 pack の次へ進めるのも C-3 の成功の後にする。
   - GC の D(確定の後、ロックの外で古い pack と参照表を消す。gc.rs の 693〜701 行付近)の削除
     (unlink)は、この判定の外に置く。消すのに失敗しても、その GC の実行が誤りで終わるだけでよい(FEED 第 4 版の
     再確認の Claude N-3)。ただし D の最後の packs/ のディレクトリの sync(gc.rs の 701 行付近)の
     失敗は、書けない状態(kind は Io、op は DirSync)に入れる。D がその誤りを受け取ると、ディレクトリの
     errseq に「報告済み」のマークが付き、後から開いた fd の sync にはもう返らない。すると後の 1a の
     packs/ の sync(新しいセグメントの名前の永続)が成功を返し、書き戻せなかったディレクトリの更新を
     帳消しにしうる(欠陥 9 と同じ形。第 14 版への Claude のレビューの中 4)。第 16 版までの「D は全部この
     判定の外」をこの項で改めた。この最後の sync は、ストアのロックを取り直してその中で行い、方針 5 の
     「閉じる手綱」から書き込みの番を取って(閉じている状態なら sync をせずに GC を終える)、
     失敗したら同じロックの中で `write_failure` を立て、マークに `Io` を書いてから番を返してロックを放す
     (第 17 版への Codex のレビューの高 1)。第 17 版の「ロックの外で sync し、失敗してからロックを取り
     直す」形では、失敗からロックを取り直すまでの間に shutdown がロックを取り、まだ `write_failure` が
     無いので `Clean` を書いて終われた。同じブートの次の起動が書ける道で開き、保留を迂回する。sync を
     ロックの中へ入れると、失敗の記録と無事な終わり方の「`write_failure` を確かめて `Clean` を書く」が
     排他になる(終わり方が先なら D は sync をせずに終わり、D が先なら終わり方は `write_failure` を見てマークを
     書き換えない)。閉じている状態で sync を飛ばした形は、D の unlink の名が永続していないかもしれない
     だけで、次の起動の recover が残骸として消す(下の「消し損ね」と同じ扱い)。unlink はロックの外の
     ままでよい。MANIFEST に無い古い pack は、ふつう次の起動の recover が残骸として消す。
     ただし消し損ねたのが封印済みの最大番号の pack で、新 pack も作らなかった形では、次の起動で
     アクティブとして生き返る。失われるものは無く、ゴミが戻るだけで、次の GC が改めて扱う(Claude 低 5)。
   - GC の B(PackWriter の tmp/ への書き込み)は、この判定の外に置く。tmp の書き込みの失敗は
     どこからも参照されず、GC が誤りで終わって tmp を消すだけで済む(C の中で追加の根を新 pack へ
     写す救済のコピー(gc.rs の 660 行付近)も tmp の PackWriter への書き込みなので、同じくこの側に
     入る。crystal の Claude 低)(今の gc.rs の 572 行付近の
     扱い)。ロックも取らない。ただし B の後の `gc_commit` の先頭で `write_failure` を見る(B の間に
     別の要求が書けない状態を立てたかもしれない)。
4. メモリの表は、今と同じく sync まで成功した追記の分しか進めない(`apply_verified` と索引への
   挿入は `append_record` の成功の後)。書けない状態のメモリの表は「最後に成功した追記まで」で、
   ディスクの再生の結果とは違いうる。追記の失敗なら差は最大 1 レコードである(sync が失敗し、
   切り詰めも失敗したが、バイトはディスクに届いていた場合)。その 1 本は 5xx を返した要求の分で、
   応答済みのものではない。書けない状態なので後続の自分のレコードは書かれず、欠陥 2 の seq の
   重なりは起きない。MANIFEST と GC の確定の失敗では、差は 1 レコードに限らない(欠陥 8。MANIFEST が
   新しい中身で永続すれば、再起動で古い pack が残骸として消え、メモリに在った索引の項目が孤児を
   含めて変わる)。それでも応答済みの ref とそこから辿れるオブジェクトは失われない: MANIFEST は
   `gc_commit` の C-3 で、新 pack に生きたオブジェクトを写し終えてから書くからである(Codex 中 3)。
   送り手から見れば「結果不明」で、再送で決着する。重複を作らないと言えるのは、同じ内容の文書の
   再取り込み(ingest の「同じ内容なら ref を書かない」)とオブジェクトの投入(内容アドレス)だけで
   ある。汎用の `PUT /v1/refs`・pin・保持表明の再送は、同じ target でも新しい seq のレコードを足す
   (store.rs の `set_ref` は同じ target を比べない)。害は reflog が 1 本伸びることだけである(Codex 中 5)。
5. 戻るのは、ストアを開き直したときだけである。戻し方は kind で案内を分ける(欠陥 9):
   - NoSpace: 空きを作ってから serve を再起動する。
   - Io: ホストを再起動する(再起動できないときは、umount・fsck・mount し直しの後に release-hold)。serve の再起動だけでは
     page cache に残った「正常に見える」末尾の後ろに書くことになりうる。
   Io の状態は serve の再起動をまたいで持ち越す(crystal の Claude 中 1)。配備のし直し・systemd の
   再起動・OOM のような、ホストを再起動しない serve の起こし直しで書き込みが戻ると、書けなかった
   レコードが page cache に残ったまま後ろに追記を重ね、次のホストの再起動で再生がそこで止まって、
   後ろの応答済みのレコードが切り捨てられうる。
   第 8 版の「誤りを見た後に tmpfs へマークを書く」形は捨てた: 誤りを見てからマークを書くまでに殺される
   形、マークを書けない形、user の `$XDG_RUNTIME_DIR` がログアウトで消える形のどれでもマークが残らない
   (第 8 版への Codex の再レビューの高 1・2)。代わりに、危険な書き込みより前に「動いている」マークを
   置き、無事な終わり方でだけ「無事に閉じた」へ書き換える(第 9 版で、マークを消す形から、状態を
   書き換える形へ改めた。第 9 版への Codex の再レビューの高 1・中):
   - マークはデータのディレクトリの `open-marker` で、大きさを固定(4 KiB)して作るときに領域を確保
     (`fallocate`)し、以後は同じ場所への上書き(`pwrite` と `fdatasync`)だけで状態を変える。確保
     済みの領域への上書きは新しい領域を要らないので、空きが無いときにも書ける見込みが高い。書けな
     ければ、下の規則でより厳しい側(書けない側)に倒れる。中身は状態・boot_id(`/proc/sys/kernel/
     random/boot_id`)・pid・開くたびの nonce(書ける道で開くたびに `/dev/urandom` から読む 16 バイト。pid の
     使い回しで別のプロセスを取り違えないため。第 18 版への Claude のレビューの低 11)・時刻。状態は `Running`・`NoSpace`・`Io`・`Clean` の 4 つ。形は、先頭の
     魔法の語・版・状態・boot_id(36 文字)・pid・nonce・時刻・それら全体の CRC32 を固定長で並べたもので、
     書くたびに全長を 1 回の `pwrite` で書けたこと(返った長さ)と `fdatasync` の成功を確かめる。
     部分書き込み・sync の失敗・更新の途中の停止で中身が不確かになりうるので、読むときは CRC と
     形を検め、読めない・短い・CRC が合わない・状態が不明なマークは `Io` と同じに扱う。「boot_id が
     違う」と言えるのは、検めを通ったマークの boot_id が今と違うときだけである(第 10 版への Codex の
     再レビューの中 1)。
   - 書く入口の開く道(serve・MCP の Local・書く CLI。どの命令がこの道かは下の「命令ごとの開き方」)は、ストアのロックを取ってマークを読み、書ける道と
     決めたら、ストアを変える最初の操作(packs/・reflog/・tmp/ の `mkdir`、tmp/ の片付け、recover の
     削除・切り詰め、`node_key` の作成、1a の開くときの sync。順は 1a の末尾)より前に `Running` を書く。
     書けなければ(短い `pwrite`・`fdatasync` の失敗・マークを作れない)、開くことの失敗にはせず、書けない道
     (保留、kind は Io、reason は「マークを書けない」)へ切り替えて開き、読み出しは答える。第 16 版までの
     「開くことの失敗」は、方針 6 の「読み出しは答え続ける」と食い違っていた(第 14 版への Claude の
     レビューの低 4)。マークは書きかけかもしれないので、次の開く道は読み直したマークに従う(検めを通らなければ
     保留が続き、release-hold が要る)。鍵が確定していないストアだけは、保留でも開けないので開くことの
     失敗にする(1a の `node_key` の項)。こうすると、その後の
     recover や開くときの sync が失敗して起動が失敗しても、マークは今のブートの `Running` のまま残り、
     同じブートの再試行は書けない道(保留)に入る。後の再試行の sync の成功で前の失敗を帳消しに
     しない(第 12 版への Codex の再レビューの高)。マークがまだ無い(初めて開く)ときは、マークを作って
     `Running` を書き、マークとデータのディレクトリを sync してから次へ進む。置き場がデータのディレクトリ
     なので、system・user・手で起こした形・CLI のどれでも同じ場所で、`ReadWritePaths` も今のままで
     よく、ログアウトでも消えない。
   - 書けない状態に入るとき: kind が Io なら、切り詰めを試みるより前に `Io` を書く。kind が NoSpace
     (切り詰めとその sync が成功した場合だけ)なら、その後で `NoSpace` を書く。`NoSpace` の更新が
     失敗したとき、次の開く道が読むマークは 3 通りある: 全長の `pwrite` が済んで `fdatasync` だけが失敗
     した形では、同じブートの読み直しで検めを通る `NoSpace` が見えうる。この形は切り詰めが永続して
     いるので、下の「同じ boot_id の `NoSpace`」のとおり普通に開いてよい。`Running` が残る形と、検め
     を通らないマークの形は、書き込みを許さない(無事に終わらなかった扱い)。試験の期待値はこの 3 通り
     に分けて書く(第 11 版への Codex の再レビューの低)。
   - 閉じる手綱(第 17 版への Claude のレビューの中 2): 終わり方の判定は、`Store` の本体とは別の、
     `Arc` で共有する小さな構造体 `CloseHandle` で行う。中身は 1 つの `Mutex` の下の「開いている途中」の旗、
     持続的な書き込みの途中の数え値 `writers`(bool ではない)、「閉じている」の段(開いている・閉じる途中・
     閉じた)、`write_failure` の写し、開くことが失敗したか(`open_failed`)、書き込みの途中でパニックしたか
     (`poisoned`)、この開き方が `Running` を書いたか(`wrote_running`)、開くたびの nonce、「閉じる要求」の旗、
     マークの fd と、それに付けた `Condvar` である。照会への答えの材料(開き方・`write_failure` の kind・pid・nonce・
     永続化済みの境界。下の「backup の写し元の検め」)は、この `Mutex` ではなく、手綱の中の別の短い `Mutex`
     (答えの写し)に置く(第 19 版への Claude のレビューの低 9。手綱の `Mutex` はマークの `fdatasync` の間も持たれる
     ので、答えがそれを待つと照会の期限に掛かる)。答えの写しを書き換えるのは、開き方・`write_failure`・境界を
     変える側で、手綱の `Mutex` を持ったまま答えの写しの `Mutex` を短く取る(取る順は手綱 → 答えの写しだけで、
     逆に取る道は無い)。答える側は答えの写しの `Mutex` だけを取る。今の CLI の書き手は `Store` を
     main のスレッドで値として持つ(main.rs の 1394 行付近の put など)ので、シグナルを受けるスレッドは
     `Store` にもストアのロックにも届かない。serve でも、`Mutex<Store>` は query や ingest が長く持ちうる。
     そこで、ストアの全ての持続的な書き込みの入口(方針 2 の一覧と、方針 3 の GC の D の sync)は、先頭で
     手綱から書き込みの番(`WriteGuard`)を取る。番を取るときは手綱の `Mutex` を短く取り、「閉じている」
     (閉じる途中か閉じた)なら `WritesDisabled` と同じ扱いで断り、そうでなければ `writers` を 1 つ増やして
     放す。番の Drop は、成功・`?` の早い戻り(`Invalid` のような障害でない誤りを含む)・パニックの巻き戻しの
     どの道でも `writers` を 1 つ減らし、0 になったら `Condvar` を鳴らす。I/O の誤りのときは、番を落とす前に
     `write_failure` を手綱の写しにも記録する(包みの中で記録してから戻るので、順は必ずそうなる)。巻き戻しの
     中の Drop(`std::thread::panicking()` が真)は、減らす前に `poisoned` を立てる(第 18 版への Claude の
     レビューの中 3)。数え値なので入れ子に耐える(第 18 版への Codex のレビューの高 1): 今のコードは
     `put_object → seal_active_pack → write_manifest` と入れ子に呼ぶ(store.rs の 912・934 行付近)ので、
     入口ごとに bool を立てて降ろすと、内側の終わりで外側も「書き込みなし」に見え、その隙に終わり方が
     `Clean` を書き、外側の `append_record` がその後に走れた。数え値なら内側の終わりでは 0 にならない。
     GC の C は C-1 から C-3 の最後の MANIFEST まで 1 つの番で覆い、D の sync も 1 つの番で覆う。serve の
     `Mutex<Store>` の外で走る書き手(GC の D、周期の書き手)と重なっても、数え値がそれぞれを数える。
     閉じる要求で新しい外側の番を閉める(第 19 版への Codex のレビューの中 3): 第 19 版では閉じる途中の段が
     `writers` が 0 のときにしか立たず、それまでは新しい外側の番も取れたので、書き込みが絶えず続くと待ち手が
     0 を見る前に次の書き手が入り、SIGTERM や shutdown が終わる保証が無かった。そこで終わり方は、待ち始める前に
     手綱の `Mutex` の中で「閉じる要求」の旗を立てる。旗が立った後は、番を取るときに、そのスレッドが既に番を
     持っているか(スレッドごとの `thread_local!` の深さの数え値。番を取ると 1 増え、番の Drop で 1 減る)を見る:
     深さが 0(外側の番)なら `WritesDisabled` と同じ扱いで断り、深さが 1 以上(持っている番の中の入れ子)なら
     通す。store.rs の入れ子(`put_object → seal_active_pack → write_manifest`、GC の C の中の MANIFEST)は全部
     同じスレッドの同期の呼び出しなので、この判定で入れ子を見分けられる。これで旗の後に `writers` は増えず、
     持っている番が返れば必ず 0 になる。閉じる途中の段はその後に立つ。GC の D の sync が旗の後に番を断られた
     形は、閉じている状態と同じく sync をせずに GC を終える。
     手綱の `Mutex` を持つのは旗と数え値の読み書きとマークの `pwrite`・`fdatasync` の間だけで、書き込みそのものの
     間は持たない。
   - 無事な終わり方は、次の順で行う(第 9 版への Codex の再レビューの高 1): 手綱の `Mutex` を取り、
     「閉じる要求」の旗を立て(上の項)、「開いている途中」が降り `writers` が 0 になるまで `Condvar` で待ち、閉じる途中の段へ移す(以後の
     全ての書き込みの入口と GC の確定は `WritesDisabled` と同じ扱いで断る)→ `wrote_running` が真で、
     `write_failure`・`open_failed`・`poisoned` のどれも無いことを確かめる → `Clean` を書く → 閉じた段へ
     移し、結果(`Clean` を書いたか、残したか)を手綱に記録する。`write_failure`・`open_failed`・`poisoned` の
     どれかがあるか、この開き方が `Running` を書いていなければ(保留で開いた、読むだけの走査で開いた)、
     マークを書き換えずに閉じた段へ移す。
     開くことの失敗(第 18 版への Claude のレビューの高 1): `Running` を書いた後に recover・開くときの sync・
     `node_key` の作成が失敗したら、開く道は「開いている途中」を降ろす前に、同じ `Mutex` の中で `open_failed`
     を立てる。第 18 版では手綱に「失敗した」の状態が無く、開く途中にシグナルが待っていると、終わり方は
     `wrote_running` が真で `write_failure` が無いのを見て `Clean` を書き、その `exit(0)` が main の `exit(1)`
     より先に走りえて、保留を迂回できた。`open_failed` は `write_failure` と同じく `Clean` を書かせない。
     「開いている途中」の旗は RAII の番(`OpeningGuard`)で立てて降ろす(第 19 版への Claude のレビューの低 12):
     開く道は旗を立てるときに番を作り、開き終えたら番の成功のマークを付けて落とす(旗を降ろす)。成功のマークの無い
     まま番が落ちたら(誤りの `?` の早い戻り、開く途中のパニックの巻き戻し)、番の Drop が同じ `Mutex` の中で
     `open_failed` を立ててから旗を降ろし、`Condvar` を鳴らす。第 19 版の手で降ろす形では、開く途中の
     パニックで旗が立ったまま残り、終わり方が SIGKILL まで待った。
     2 度呼び(第 18 版への Claude のレビューの低 10): ExecStop の後の SIGTERM、Drop とシグナル、shutdown の
     2 本のように、終わり方は何度も呼ばれうる。最初の呼び手だけが上の手順を踏み、後の呼び手は閉じた段に
     なるまで `Condvar` で待って、記録された結果を受け取る(マークを 2 度書かない)。プロセスを終える形の
     入口 `finish(code)` は、この結果を受け取ってから終了コードを決める: マークを残したときは、呼び手の渡した
     code に依らず 1 にする(シグナルの閉じ方の 0 や 130 が、失敗の 1 を追い越さない)。`finish` は 1 つの
     `Once` で囲み、最初の呼び手だけが `process::exit` を呼び、後の呼び手はプロセスが終わるまで戻らない
     (2 つのスレッドから同時に `exit` を呼ばない)。閉じる途中か閉じた段の手綱に対して開く道(MCP の
     Local の `exec` の失敗の後の開き直しなど)が走ったら、開くことを断る。
     手綱は `Store` を持たないスレッドからも使えるので、シグナルのスレッドも shutdown の handler も
     同じ関数を呼べる。この関数はストアのロック(serve の `Mutex<Store>`)を持たずに呼ぶ(GC の D の sync は
     ストアのロックの中で書き込みの番を取るので、ストアのロックを持ったまま番の返りを待つと互いに
     待つ)。shutdown の API は今、終了の旗を返して http.rs が
     `process::exit(0)` を呼ぶだけなので、この順を踏む関数を置き、shutdown の API・CLI の終わり・
     MCP の Local の終わりから呼ぶ。CLI の終わりは正常終了に限らない: ストアを開いた後の誤りでの
     終わり(例: 今の CLI の sync は、相手に繋がらないときやハッシュが合わないときに main.rs から直接
     `process::exit(1)` する)も、終了コードを決めた後にこの関数を通してから終える。`Clean` へ書き換え
     るかは終了コードでなく `write_failure` の有無で決める。ストアを開いた後の CLI の `process::exit`
     は、この関数を通る 1 つの終わり方に寄せる(第 15 版への Codex の再レビューの中)。
     ストアを開いた後に抜ける道は CLI の sync だけではない(第 14 版への Claude のレビューの中 1)。
     serve は今、ストアを開いてから束縛し(main.rs の 1908〜1949 行付近)、束縛の失敗は
     `process::exit(1)` で抜ける。main.rs には誤りでの `process::exit` が 39 箇所あり、CLI の SIGINT
     (Ctrl-C)と MCP の Local の SIGTERM も今は手続きなしで落ちる。これらがどれも `Running` を残すと、
     ポートの塞がりや取り込みの中断のたびにホストの再起動が要る。そこで次の 3 つにする:
     (a) 起動の時点で分かる断りは `Store::open` より前に済ませる。serve は束縛と、API_AUTH の A1・A2 の
     起動時の断り(束縛先の字面、Linux 以外、許す集合に overflowuid)を先に行い、全部通ってから
     ストアを開く。「listening on」の 1 行はストアを開き終えた後に出す(今の順の理由は、待つ側が
     1 行を見た後で落ちられると騙されることなので、1 行の位置を保てば束縛を先にしてよい。束縛から
     開き終わるまでに来た接続はカーネルの backlog で待つ)。
     (b) ストアを開いた後の抜け道は、全部この関数を通る 1 つの終わり方に寄せ、`process::exit` を直接
     呼ばない(`?` で main から返る道は下の Drop が受ける)。
     (c) serve・書く CLI・MCP の Local は SIGTERM と SIGINT を受け、この関数を通して終える。依存を
     足さない制約の下で、std と `extern "C"` の `pthread_sigmask`(スレッドを作る前に 2 つを塞ぐ)と、
     専用のスレッドの `sigwait`(または signalfd)で受ける。受ける輪と閉じる仕事は分ける(第 18 版への
     Codex のレビューの中 4): 第 18 版では受けたスレッド自身が終わり方を呼んで `Condvar` で待つので、その間の
     2 度目は(全スレッドで塞いであるので)保留のまま誰にも受け取られず、「すぐ終える」へ進めなかった。
     受ける輪のスレッドは、1 度目を受けたら `CloseHandle` の複製を持つ閉じる役のスレッドを 1 本作って
     `finish(シグナルに応じた code)` を任せ、自分はすぐ `sigwait` へ戻る。閉じる役は、書き込みの番が全部
     返るのを待って閉じる途中の段へ移し、`Clean` を書いてからプロセスを終える(第 17 版への Claude の
     レビューの中 2)。その間に 2 度目の SIGINT か SIGTERM を受けたら、受ける輪がマークを書き換えずにすぐ終える
     (`extern "C"` の `_exit` で、atexit の処理を走らせない。終了コードは serve と MCP の Local が 1、書く CLI が
     128 とシグナルの番号の和)。`Running` が残り、同じブートの次の起動は保留になる(止まらない取り込みを
     操作者が打ち切る道)。閉じる役が `Clean` を書いている最中に `_exit` が走っても、マークは 1 回の `pwrite` の
     全長か CRC で検め、書きかけなら保留に倒れる(安全な側)。
     シグナルが開く途中(`Running` を書いた後、recover や開くときの sync の最中)に来たら、閉じる役は手綱の
     「開いている途中」が降りるまで待ち、開き終えてから同じ手順で閉じる。開くことが失敗したら、開く道が
     「開いている途中」を降ろす前に `open_failed` を立てているので、閉じる役は `Clean` を書かず、`finish` は
     1 で終える(マークは `Running` のまま。第 17 版への Claude のレビューの低 6、第 18 版への Claude のレビューの
     高 1)。main の側の開くことの失敗も同じ `finish` を通るので、どちらが先でも終了コードは 1 である。シグナルを塞ぐ
     のはストアを開くより前(スレッドを作る前)なので、開く途中のシグナルは既定の動作で落とさず、保留中
     として待つスレッドへ届く。
     終了コード(第 17 版への Claude のレビューの低 5): serve と MCP の Local は、SIGTERM でも SIGINT でも、
     `Clean` を書いて閉じたら 0 で終える。systemd は SIGTERM の後の 143 を失敗と数えるので、stop のたびに
     unit が failed にならないよう 0 にする(テンプレートに `SuccessExitStatus=143` は足さない)。
     `write_failure` があってマークを残したとき・`Clean` を書けなかったときは 1 で終え、systemd の記録にも
     失敗として残す。書く CLI は、閉じ方が無事でも作業を途中で打ち切られているので、128 とシグナルの
     番号の和(SIGINT なら 130)で終え、呼んだスクリプトが中断を見分けられるようにする。
     Store の Drop は、`wrote_running` が真で(書ける道で開き、この開き方自身が `Running` を書いた)、
     `write_failure`・`open_failed`・`poisoned` が無く、持続的な書き込みの途中でなく(手綱の `writers` が 0)、
     パニックの巻き戻しの中でもなければ、上の終わり方(プロセスを終えない形)を呼んで `Clean` を書く(第 14 版への Claude のレビューの中 2)。読むだけの
     走査で開いたストアと保留で開いたストアの Drop は、マークを一切書かない(第 17 版への Claude のレビューの
     中 1。読むだけの走査はマークを読まず `write_failure` も持たないので、`write_failure` の有無だけで決めると、
     保留のストアに `uniqnode status` を当てた終わりに Drop が `Clean` を書き、保留を解いてしまう)。CLI が `?` で main から
     返る形と、試験がプロセスの中でストアを落として開き直す形(tests/gc_crash.rs の 167 行付近など)が、
     これで無事な終わり方になる。書き込みの途中やパニックで落ちたストアは `Running` のまま残す
     (書きかけの末尾を無事と言わない)。書き込みの番を持ったスレッドがパニックで巻き戻った後は、
     `poisoned` が立つので、serve の終わり方も SIGTERM の閉じ方も `writers` の数え値を待ち続けず(番の Drop が
     減らしている)、マークを残して 1 で終える(第 18 版への Claude のレビューの中 3。第 18 版では、早い戻りや
     パニックで旗が立ったままになり、終わり方が SIGKILL まで待った)。
     shutdown の API は、`Clean` を書いて `fdatasync` が成功してから応答を返す。今の http.rs(167〜172
     行付近)は応答を書いてから `process::exit(0)` するので、この関数は応答を作る前(handler の中)で
     呼ぶ。`write_failure` があって書き換えなかったとき・`Clean` を書けなかったときは、応答の本文に
     そう言う(`"marker":"clean"` か `"marker":"left"` と理由)。ExecStop はその本文を journal に残す。
     ExecStop が返った時点で、マークが `Clean` で永続しているか、残した理由が journal にあるかのどちらかに
     なるようにするため(第 14 版への Claude のレビューの低 7)。MCP の Local は、実行ファイルが更新されると自分を
     `exec` で差し替え(mcp.rs の `exec_replacement`)、成功すれば終わりの処理へ戻らない。そこで
     `exec` の前にもこの関数を呼んで `Clean` を書き、ストアを閉じる。`exec` が失敗して旧イメージの
     まま続けるときは、開く道(ロックを取り直し、マークを読み、書ける道なら `Running` を書く)をやり直し、
     `Running` を書けるまで書き込みを受け付けない(第 11 版への Codex の再レビューの中 2)。
     query の保存・health・他の要求のどれも、`Clean` を書いた後には持続的な書き込みをしない(閉じて
     いる状態が手綱の中で断るため)。
   - 開くとき: マークが無い、`Clean`、または boot_id が今と違う(ホストを再起動した後で page cache は
     消えている)なら、recover に任せて普通に開く。同じ boot_id の `NoSpace` なら、切り詰めは永続して
     いるので普通に開く(空きを作ってから serve を再起動する、の戻し方がそのまま効く)。同じ boot_id
     の `Running`(前のプロセスが殺された・落ちた)と `Io` と、検めを通らないマークは、書けない状態
     (kind は Io、reason は「前のプロセスが無事に終わらなかった」か元の WriteFailure)で開き、読み
     出しは答える。
   - 開く道は、マークを読んだ直後に 2 つに分かれる(第 10 版への Codex の再レビューの中 2)。書ける道は、
     先に `Running` を書き(上の項)、その後で今の recover(残骸の削除・尻切れの切り詰めとその sync)
     と 1a の開くときの sync を行い、全部が済んでから書き込みを受け付ける。書けない道(上の保留)は、マークを書き換えず、削除・切り詰め・sync を一切しない読むだけの
     走査で、最初の尻切れのところまでを索引に載せ、読み出しの表を作る。今の `Store::open` は必ず
     recover を呼んで切り詰めと sync をするので、読むだけの走査を別の関数に分ける。こうして、書き
     込みや sync が失敗し続ける同じブートの中でも、serve は起きて status と既存のデータを答える。
     1a の「開くときの sync の失敗は、開くことの失敗」は書ける道だけに掛かる。
   - 保留で開いた serve は、ピアが引く複製の口 `GET /v1/replication/signers` と
     `GET /v1/replication/refs`(api.rs の 260・2137 行付近。中身は store.rs の `signers` と
     `export_ref_records`、1344〜1354 行付近)に 503 と理由を返す(第 14 版への Claude のレビューの高 1)。
     読むだけの走査は尻切れの手前までの完全なレコードを採用するが、中身を sync しない。Io の後に完全な
     レコード R(seq n)が page cache にだけ残っていると、同じブートで起こし直した serve は保留で開き、
     走査が R を採用して `signer_last_seq` が n になるので、export の `seq <= signer_last_seq` の絞りでは
     止まらない。ピア(例えば graph_a の毎分の pull)が R を取り込んだ後にホストを再起動すると、R は
     ディスクから消え、こちらは seq n を別のレコード R′ に使い直し、ピアは R′ を `AlreadyKnown` として
     捨てるので、同じ署名者の seq が 2 系統に割れる。503 は、ストアを書ける道で開き直す(1a の開くとき
     の sync が採用したレコードの中身を永続させる)まで続く。保留は同じプロセスの中では解けないので、
     保留で開いた serve の間はずっと 503 である。実行中に書けない状態へ入った serve は、メモリの表が
     sync まで成功した分しか進まないので、この口を閉じなくてよい(「外から見える形」の export の絞りで
     足りる)。
   - 戻し方(Io と、無事に終わらなかったもの): 既定はホストの再起動だけである。カーネルのログに
     誤りが無いことは再開の根拠にならない(書き戻しの誤りは報告された後は見えなくなり、sync の段の
     ENOSPC も Io に入る。第 9 版への Codex の再レビューの高 2)。ホストを再起動できないときの代わりは、
     ストアを置いたファイルシステムを umount して fsck し、mount し直して page cache を捨てた後に、
     `uniqnode release-hold <dir>` でマークを `Clean` にすることである。検めを通らない
     マーク(読めない・短い・CRC が合わない・状態が不明)は boot_id を信用しないので、ホストを再起動
     しても同じ判定のまま保留が続く。この形は、再起動の後でも release-hold が要る(案内の文もそう
     書き分ける。第 11 版への Codex の再レビューの中 1)。release-hold は
     ストアのロックを取って行い(serve や他の CLI が開いている間は断る)、fsck と mount し直しは
     操作者の作業として案内の文に書く。
   - 保留の照会(第 20 版への Codex と Claude のレビューの Codex 高 1): `uniqnode hold-status <dir>`
     は、release-hold と同じくストアのロックを取り(開いているプロセスがいれば断る)、マークを読むだけで書かない。
     書ける道がそのまま開いてよい形(マークが無い、`Clean`、検めを通る boot_id の違うマーク、同じ boot_id の
     `NoSpace`)なら状態を 1 行言って 0、保留の形(同じ boot_id の `Running` と `Io`、検めを通らないマーク)なら
     理由と上の戻し方を言って 3、ロックを取れない・ストアでない道などの誤りは 1、使い方の誤りは 2 で終える。
     「S1b より前のバイナリへ戻す」の検めに使う。
   - CLI の形(第 21 版への Codex と Claude のレビューの Claude 中): 2 つとも main.rs の
     `uniqnode <command> <data_dir> [args]`(main.rs の 17 行付近の使い方と、1455 行付近の `run` の `match command`
     による振り分け。第 22 版が振り分けとしていた 714〜731 行付近は `main` の前置きの検査で、振り分けではない。
     第 22 版への Codex と Claude のレビューの Claude 低 7)に従い、
     `uniqnode hold-status <dir>` と `uniqnode release-hold <dir>` とする(第 21 版までの
     `uniqnode store hold-status --data-dir <dir>` の形は main.rs に無い)。S1b より前のバイナリは未知の命令を
     使い方の誤りとして 2 で終える(main.rs の 2257 行付近の、`run` の末尾の `_ => usage()`)ので、終了コード 2 は「この版は
     hold-status を知らないか、引数を誤った」と読め、どちらも検めていない側に倒す。docs/mop/SYSTEMD.md が操作者に打たせる字句と CLI の名が食い違わないよう、
     repo_hygiene の試験で照らす(must/0023。完了条件)。
   - 戻す前の検め(第 27 版。第 26 版への Codex のレビューの高 1・高 2 と、それまでの全部のレビューの門の指摘。
     第 28 版で第 27 版への Codex と Claude のレビューを取り込んだ。実装は S1d。「段取り」):
     `uniqnode legacy-rollback-preflight <固定した退避> --stage running|stopped --state <状態のディレクトリ>`。
     「S1b より前のバイナリへ戻す」の命令(docs/mop/SYSTEMD.md)が、何かを止める前・止めた後・旧い名の unit を展開
     した後に打つ。全部のストアを見るので特別な 1 つのストアは無く、`<data_dir>` の位置には固定した退避のディレクトリ
     (旧いバイナリ `uniqnode` と `units.tar.gz` を持つ)を置く。`admin-keygen <keyfile>` や `cert-make` と同じく、
     データのディレクトリを取らない命令の形である。`--state` は命令の状態のディレクトリ(restart・default-enabled・
     default-active)で、無ければ記録が無いものとし、あるのに読めなければ断る。検めることは次の 4 つで、どれも
     読めない・分からないときは断る側に倒す。
     - 読み口(第 28 版。第 27 版への Claude のレビューの中 3): node は依存を持たない(should/0101。node/Cargo.toml の
       `[dependencies]` は空)ので、D-Bus の client も tar の読み手も crate で足さない。systemd の性質は絶対の道の
       `/usr/bin/busctl --json=short`(`call org.freedesktop.systemd1 /org/freedesktop/systemd1
       org.freedesktop.systemd1.Manager ListUnitsByPatterns`・`ListUnitFilesByPatterns`・`LoadUnit`・`get-property` の
       `UnitPath` と各 unit の性質)を子プロセスで走らせ、その JSON を node/src/json.rs の読み手で読む。今の json.rs は
       `true` と `false` をどちらも値の無い `Json::Bool` に読む(json.rs の 182〜189 行付近)ので、D-Bus の boolean の
       `NeedDaemonReload` と `RemainAfterExit` の真偽を区別できない(第 29 版。第 28 版への Codex のレビューの中 4)。
       S1d の作業に、これを `Json::Bool(bool)` へ拡げて今の呼び手を直すことを含める(今 `Json::Bool` を作り読むのは
       json.rs の中だけ。2026-10-01 に node/src と node/tests を grep で確かめた。mcp.rs と main.rs の `Value::Bool` は
       別の型)。units.tar.gz は `/usr/bin/tar -tzf` で
       要素の名を、`/usr/bin/tar -xOzf <退避>/units.tar.gz <要素>` で要素のバイト列を読む。/proc は道の根を差し替え
       られる読み手で読む。この 3 つ(systemd の性質、tar の要素、/proc の根)は 1 つの差し替えられる層(trait)の
       後ろに置き、試験の据え物はその層の偽物を与える。子プロセスの失敗・JSON の形の違い・知らない型は断りに倒す。
       PATH は使わない(root で走るので、道は絶対で書く)。
     - unit を数える(第 28 版。第 27 版への Codex と Claude のレビューの高 1): 第 27 版は D-Bus の
       `ListUnitsByPatterns` で数えていたが、これは systemd に読み込まれている unit しか返さない。止めて disable
       した `@default`、止めた後に systemd が捨てた unit、tar から展開しただけでまだ読み込まれていない旧い名の unit
       が数えから漏れ、そのストアを検めないまま、命令の起こす段が旧いバイナリで起こしえた。そこで読み込みの状態に
       依らずに数える。第 28 版はこのとき読み込み済みの一覧を和に置き換えたので、enable せずに起こしたテンプレートの
       インスタンス(とくに timer。待つ間はプロセスが無く /proc の検めにもかからず、後で共有のバイナリを走らせる
       service を起こしうる)と、drop-in の名が `override.conf` でないインスタンス(`10-local.conf` や
       `/run/systemd/system.control/<unit>.d/50-*.conf`)を漏らした(第 29 版。第 28 版への Codex のレビューの高 1・
       Claude のレビューの中 1)。名の集合は次の和である: `ListUnitsByPatterns`(状態で絞らず、名は `uniqnode-*`)の
       読み込み済みの unit、`ListUnitFilesByPatterns` の `uniqnode-*` の unit のファイル(テンプレート
       自身は数えず、インスタンスを生む元として使う)、Manager の `UnitPath` の各ディレクトリ(vega では
       /etc/systemd/system.control・/run/systemd/system.control・/run/systemd/transient・/etc/systemd/system・
       /run/systemd/system・/lib/systemd/system と generator の置き場を含む 13 個。2026-10-01 に
       `systemctl show -p UnitPath` で確かめた)の `uniqnode-*.d/` のうち `*.conf` を 1 つでも持つものの名(drop-in の
       名に依らず全部の `*.conf` を見る。テンプレートの drop-in のディレクトリ `uniqnode-*@.service.d/` はインスタンスを
       生まないので名に数えず、各インスタンスの DropInPaths で比べる)、同じディレクトリの `*.wants/`・`*.requires/`・
       `*.upholds/` の下の `uniqnode-*` の symlink の名(enable されたインスタンス)、install の LEGACY_UNITS、固定した
       退避の units.tar.gz の要素の unit の名、`--state` の 3 つのファイルの名、下の「起こす依存の先」のうち
       `uniqnode-*` の名。型: 和のどこから来ても、名の型が service でも timer でもない `uniqnode-*`(socket・path・
       mount・target など)は、名を言って断る(第 29 版。socket と path は service を起こしうるので、それで起きる
       service を検めの外で起こす道を閉じられない。数えて検めるより断る方が小さい)。alias: 出力の名は `Id` である。
       問い合わせた名の `Id` がその名と違う(alias の symlink、別の名の unit のファイルへの symlink)なら、両方の名を
       言って断る。同じ `Id` が和の複数の元から来ても 1 度だけ数える。各々に
       `LoadUnit`(読み込むだけで、起こさず、enable も変えない)を打ってから性質を読む。`LoadState` が `not-found` で
       ファイルも無い名は、LEGACY_UNITS と退避の要素なら「無い」として数えず、`--state` に記録された名なら断る
       (記録があるのに数えられない unit は起こせない)。`loaded` でない他の `LoadState`(`masked`・`error`・
       `bad-setting`)は断る。`NeedDaemonReload` が `no` でない unit も断る(読んだ性質がディスクのファイルと違いうる。
       第 27 版への Claude のレビューの低 8)。
     - unit を通す: install が描く unit(`uniqnode-serve@`・`uniqnode-viewer@`・`uniqnode-backup@` のインスタンス)は、
       install.rs を唯一の正として、その unit の drop-in から Options を読み戻し(`drop_ins` の逆)、描き直したものと
       次を 1 つずつ比べ、全部が等しいときだけ通す。読み戻した Options は、install の `normalize`(install.rs の 945 行
       付近。`check_instance`・`check_listen`・`check_after_unit`・`check_agent_writable`・`check_agent_collection`・
       `check_agent_graph`・`firewall_allow_entries` などの install の検めを含む)を通り、かつ `normalize` を通しても
       変わらないことを求める(第 28 版。第 27 版への Claude のレビューの中 1。install が描きえない Options から描き
       直して一致させる道を閉じる)。`drop_ins` が Options の外から取る入力も読み戻しの対象として名を挙げる:
       `tool_path`(drop-in の `Environment=PATH=` の値。`tool_path()` の value の形でなければ断る)と
       `firewall_backend`(serve の drop-in の `ExecStartPre=+<nft> -f <道>` から `Nft` とその道を、ufw の形からは
       `Ufw` を読み、どちらの形でもない ExecStartPre は断る。nft の規則ファイルも描いたもののバイト列と比べる)。
       比べるもの: FragmentPath と DropInPaths(テンプレートの現物と install の drop-in だけで、どちらのバイト列も描いた
       ものと同じ)、ExecCondition・ExecStartPre・ExecStart・ExecStartPost・ExecReload・ExecStop・ExecStopPost の道と
       引数の並びと接頭のマーク(`${UNIQNODE_DATA_DIR}` などは展開する前の字句。`+`・`@`・`:`・`!`・`-` のマークは systemd 249
       では `ExecStartEx` などの `Ex` の性質の flags にしか出ないので、`Ex` の性質を読み、無ければ断る。第 27 版への
       Claude のレビューの中 4)、Environment(テンプレートと drop-in を systemd と同じ規則で重ねた並び。後の代入が
       同じ名を上書きしたときの位置は、実物の busctl の JSON から取った据え物で決める)、EnvironmentFiles(空)、
       WorkingDirectory、RootDirectory・RootImage(空)、BindPaths・BindReadOnlyPaths・TemporaryFileSystem・
       MountImages(空)、User。ProtectHome= のように install 自身が書く設定は、描いたものと同じなので通る。timer は、
       それが起こす service が通るときだけ通す。旧い名の unit(LEGACY_UNITS)は今の install が描かないので、固定した
       退避の `units.tar.gz` の要素を描いたものの代わりにし、unit の現物と drop-in がそのバイト列と同じで、上の空で
       あるべき性質が空で、対象のバイナリを走らせる行の第 2 引数が `${UNIQNODE_DATA_DIR}` でその値が絶対の道のときだけ
       通す。`@default` と旧い名の unit の UnitFileState は `enabled`・`disabled`・`static`・`indirect` のどれかに限り、
       `enabled-runtime`・`linked`・`masked` などは断る(第 27 版への Claude のレビューの低 6。シェルの側は全部の group
       に同じ限りを掛ける)。
     - install が描かない unit(第 28 版。第 27 版への Claude のレビューの高 2): 第 27 版は「どの Exec* でも対象の
       バイナリを走らせないときだけ通す」としたが、これは対象のバイナリを数え上げる拒みの一覧で、包みのスクリプト
       (/usr/local/bin/pull.sh の中で共有のバイナリを呼ぶ)、/usr/bin/env・nice・timeout・flock のような他の
       プログラムを起こすプログラム、共有のバイナリへの symlink を漏らす。そこで許しの一覧にする: どの Exec*
       (ExecCondition から ExecStopPost まで全部)の道も、realpath で解いた道と inode が、明示の許しの一覧の
       どれかの realpath と inode に一致するときだけ通す(inode は `st_dev` と `st_ino` の対で比べ、別のファイル
       システムで番号だけが同じものを同じと見ない。第 29 版の低 4。このセクションの inode の比べは全部この対である)。
       一覧は node のコードの定数で、今は `/usr/bin/curl` だけで
       ある(vega の uniqnode-graph-pull が走らせるのはこれだけ。2026-10-01 に `systemctl show -p ExecStart
       uniqnode-graph-pull.service` で確かめた)。許しの一覧の実物の inode が対象のバイナリの inode と同じなら、それも
       断る。docs/mop/SYSTEMD.md の例の ingest-git(git)は一覧に無いので、それをインストールした機械では断られる。足すときは
       コードの定数と据え物の試験を一緒に足す(決め: 設定で足せる形にすると、許しの一覧が試験の外で育ち、
       レビューのたびに漏れが見つかった第 21〜26 版の形に戻るため)。他は全部断る。対象のバイナリは、通った unit
       が描く `--bin`、固定した退避の `uniqnode`、検め手自身(`/proc/self/exe`)である。
     - 起こす依存の先(第 29 版。第 28 版への Codex のレビューの中 5): install が `--after` から描く `Wants=`(vega
       では wg-quick@wg1.service)は `uniqnode-*` の外の unit で、親が起きるときに一緒に起きる。第 28 版は検めずに
       既知の限界に書き、旧いバイナリを起こしうるなら戻す前に止めておくとしたが、`Wants=` の先は親の起動で起こし
       直されるので、止めておいても止まったままにならない。第 29 版はこれを `LoadState` が `masked` のときだけ通したが、
       mask は走っている unit を止めず(待った後に共有のバイナリを呼ぶ常駐のシェルなら、mask の後も走り続け、検めの
       瞬間にプロセスが無ければ /proc の検めも通る)、`Requires=`・`BindsTo=` の先を mask すると差し替えの後に親を
       起こせず、runtime の mask は再起動で外れ、やめるときの unmask の案内も漏れた(第 30 版。第 29 版への Codex の
       レビューの高 1・中 5・低 7、Claude のレビューの低 2)。第 30 版の規則(第 31 版で型による除外を改めた): 数えた
       unit の `Wants`・`Requires`・`BindsTo`・`Upholds`・`OnFailure`・`OnSuccess` の先のうち、`uniqnode-*` でないもの
       (`uniqnode-*` の先は上の数えに足す)は、次の「標準の基盤の依存の先」の一覧の項目か、その下の「安全と確かめた
       依存の先」の一覧の項目と全部一致するときだけ通し、他は型に依らず断る。
       標準の基盤の依存の先(第 31 版。第 30 版への Codex のレビューの高 1): 第 30 版は型が target・slice・mount・
       device・swap の先を「systemd が暗に足す依存」として型だけで通した。だが target は依存を通じて service を起こす
       (systemd 249 の systemd.target(5))ので、install で `--after helper.target` を描き、helper.target が
       `Wants=helper.service` を持ち、helper が共有のバイナリで別のストアを開く形を、helper を検めずに通した(検めの
       瞬間に helper が止まっていれば /proc の検めにも出ず、差し替えの後の親の起動が旧いバイナリで helper を起こす)。
       第 31 版は型で通すのをやめ、node のコードの定数の名の一覧に載り、項目の形と全部一致する先だけを、その先を
       辿らずに通す。一覧は、2026-10-01 に vega で `systemctl show` を読むだけで確かめた、数えた unit(旧い名と `@` の
       serve・viewer・backup、graph-pull)と wg-quick@wg1.service が実際に持つ、`uniqnode-*` でも wg-quick@wg1.service
       でもない起こす依存の先の全部である: sysinit.target、network-online.target、nss-lookup.target、-.mount、
       tmp.mount、-.slice、system.slice、`system-uniqnode\x2dserve.slice`・`system-uniqnode\x2dviewer.slice`・
       `system-uniqnode\x2dbackup.slice`(テンプレートのインスタンスに systemd が足す slice)、`system-wg\x2dquick.slice`。
       項目が固定するもの: `LoadState`(tmp.mount は vega では `not-found` で、`Wants` の辺に限りそれを通す。他は
       `loaded`)、FragmentPath(target は /lib/systemd/system/<名>、-.mount は /run/systemd/generator/-.mount、slice と
       tmp.mount は空)、DropInPaths が空、その項目自身の `Wants`・`Requires`・`BindsTo`・`Upholds`・`OnFailure`・
       `OnSuccess` の集合が vega で読んだものと同じこと(nss-lookup.target と tmp.mount と -.slice は空、-.mount と
       system.slice は `Requires=-.slice`、上の 4 つのテンプレートの slice は `Requires=system.slice`、
       network-online.target は `Wants=systemd-networkd-wait-online.service NetworkManager-wait-online.service`)。
       集合が変われば(/etc/systemd/system の `<名>.wants/` に symlink を足した形を含む)、項目の名と違いを言って断る。
       sysinit.target だけは集合を固定しない: その `Wants` は起動の基盤の 40 を超える service・mount で(2026-10-01 の
       vega の値)、systemd などのパッケージの更新で変わり、固定すると更新のたびに戻す道が断られる。sysinit.target は
       起動のたびに必ず起き、その先は戻す前からホストで走っているものなので、FragmentPath・DropInPaths が空・
       `ActiveState` が active であることだけを固定し、その `Wants` の中身の変化は既知の限界とする(「S1b より前の
       バイナリへ戻す」)。一覧に無い target・slice・mount・device・swap は、型に依らず、先の名と辺の種類を言って断る。
       辿るか断るかの決め: 断る。一覧に無い target を辿ると、その先はたいていベンダーの service で、Exec* の行の全体を
       固定する許しの一覧に載らないので、結局断ることになる。辿る実装は、どこで止めるか(基盤の target に着いたら
       止めるか)の規則と輪の検出と据え物を足し、第 21〜30 版で漏れが見つかり続けた数え上げの面を広げる。断る方が
       小さく、閉じる形である。直し方は他の断りと同じく、その依存の無い形で install を打ち直すことである。一覧に
       足すときは、下の一覧と同じく、コードの定数と据え物の試験を一緒に足す。
       安全と確かめた依存の先: 上の一覧に無い先は、`Wants` の辺で結ばれ、かつ node のコードの定数の「安全と確かめた
       依存の先」の一覧に載り、その項目の形と全部一致するときだけ通す。`LoadState` は `loaded` でなければならず(`masked` も断る)、走っていても
       止まっていても通す。一覧は今は `wg-quick@wg1.service` の 1 項目で、項目は次を固定する(2026-10-01 に vega で
       `systemctl show` と `stat`・`realpath`・`sha256sum` を読むだけで確かめた値): FragmentPath が
       /lib/systemd/system/wg-quick@.service でそのバイト列の sha256 が 2a7a894a2f396894d061f260f8373809ade98bb78d6d00c44d3ba305c12152cd、
       DropInPaths が空、Environment が `WG_ENDPOINT_RESOLUTION_RETRIES=infinity` だけ、EnvironmentFiles・User が空、
       ExecStart が `/usr/bin/wg-quick up wg1`、ExecStop が `/usr/bin/wg-quick down wg1`、ExecReload が
       `/bin/bash -c 'exec /usr/bin/wg syncconf wg1 <(exec /usr/bin/wg-quick strip wg1)'`(引数の並びの字句どおり)、
       他の Exec* は無い。Exec* の道は realpath と inode(`st_dev` と `st_ino` の対)でも比べ、/usr/bin/wg-quick は
       realpath がそれ自身、/bin/bash は /usr/bin/bash に解ける(どちらも 2026-10-01 の vega の値。inode は検めが走る
       ときに読み、対象のバイナリの inode と同じなら断る)。wg-quick は bash のスクリプトで、/etc/wireguard/wg1.conf の
       `PreUp`・`PostUp`・`PreDown`・`PostDown` を bash で走らせるので、検め手(root で走る)はその設定ファイルを読み、
       それらの鍵(大文字と小文字を区別しない。wg-quick と同じ読み方)が 1 つでもあれば断る。vega の wg1.conf にそれらが
       あるかは確かめていない(/etc/wireguard は root でないと読めない)。S1d を始める前に、操作者に読むだけの確かめを
       頼む(第 31 版。「段取り」の「S1d を始める前の操作者への依頼」)。あれば、この項目の形では vega の wg1 が断られる
       ので、S1d の差分の設計を始める前に扱いを決める。項目の unit 自身の起こす依存の先にも同じ規則を掛ける
       (wg-quick@.service の `Wants` は network-online.target と nss-lookup.target、`Requires` は `system-wg\x2dquick.slice`
       と sysinit.target で、どれも上の標準の基盤の依存の先の一覧の項目なので、形が一致すれば通る。第 31 版で直した。
       第 30 版は「型が target なので通る」としていた)。
       更新による断り(第 31 版。第 30 版への Claude のレビューの低 1): 項目の FragmentPath と /usr/bin/wg-quick は
       wireguard-tools のパッケージのもので(2026-10-01 に `dpkg -S` で確かめた)、vega には unattended-upgrades が入り
       (`APT::Periodic::Unattended-Upgrade "1"`、Allowed-Origins に jammy と jammy-security。wireguard-tools は
       Package-Blacklist に無い)、wireguard-tools の更新が自動で入りうる。更新で unit のファイルのバイト列か Exec* の行が
       変われば sha256 か字句が一致しなくなり、戻す道が要るまさにそのときに検めが断る。断りの標準エラーは、項目の
       どの値が違うかと、wireguard-tools の更新(`/var/log/apt/history.log` と `/var/log/unattended-upgrades/`)で
       変わったかもしれないことを言い、直し方を 2 つ並べる: (a) 新しい形を vega で読むだけで確かめ、一覧の定数と
       据え物を S1d 以後の差分で改め、ビルドして install で再インストールする(コードの変更とレビューとビルドの時間がかかる)。
       (b) `--after` を外して install を打ち直す。そのコストは、serve が wg1 より先に起きうることで、読み口 7441
       (10.10.128.1:7441)の束縛が wg1 のアドレスより先に走って失敗し、`Restart=on-failure` の起き直しで wg1 が
       上がるまで読み口が答えない(lamalium の保存と検索がその間失敗する)ことである。起き直しは 2 秒おきで、起動の
       回数の上限(vega の serve は `StartLimitBurst=5`・`StartLimitIntervalUSec=10s`。2026-10-01 に `systemctl show` で
       確かめた)に当たれば、手で起こすまで failed のまま止まる。
       走ったまま通す理由: 項目の形の unit は共有のバイナリを走らせない(道も inode も対象のバイナリと違い、設定の鍵も
       無い)ので、旧いバイナリを使う間に親の起動で起きても、検めていないストアを開かない。mask が要らないので、
       unmask の案内も、再起動で mask が外れる限界も無い。それ以外は、`LoadState` に依らず(`masked` でも)、先の名と
       辺の種類を言って断る。直し方は、その依存を持たない形で install を打ち直してから検めを打ち直すことだけで、
       できなければ戻せない(第 30 版の決め: mask を直し方から外したのは、上の 3 つの穴を案内で塞げないため)。
       一覧に足すときは、許しの一覧と同じく、コードの定数と据え物の試験を一緒に足す。Exec* の道の許しの一覧
       (install が描かない `uniqnode-*` の unit 向け)に wg-quick や bash を足さず、項目ごとに行の全体を固定する
       理由は、第 28 版と同じく、道だけを許すと bash のような解釈系がどの引数でも通り、一覧の意味が崩れるからである。
     - ストア: 通った unit の描かれた `UNIQNODE_DATA_DIR` から取る。絶対の道で、制御文字を含まないことを確かめ、
       解いた道が元の道と同じ(symlink を含まない)ディレクトリで、持ち主が unit の User= の uid であることを求める。
     - プロセス: /proc の全プロセスを読む(第 23 版からの門と同じく閉じる形)。実行ファイルの道か inode を読めない
       生きたプロセスは、消えた・ゾンビ・カーネルのスレッドと確かめたものを除き、unit の中でも外でも断る。
       対象のバイナリ(道か inode の一致。道の末尾の「 (deleted)」は外して比べる)を走らせるものも断る。除くのは
       検め手自身の pid と、`--stage running` で、描いたものと一致して通った unit と旧い名の unit の cgroup の中の
       プロセスだけである(install が描かない unit の cgroup の中のものは除かない。第 27 版への Claude のレビューの
       高 2)。`--stage stopped` では cgroup の中のものも断り、数えた unit が全部 `inactive` か `failed` であることも
       求める。
     - 保留(`--stage stopped` だけ。動いている serve はロックと自分の `Running` を持つので、止める前には判定しない):
       各ストアに hold-status と同じ判定をプロセスの中で打ち、ストアごとに 0・3・1 を道とともに標準エラーへ言う。
     出力: 標準出力に、数えた unit の全部を、止まっているか動いているかや enable の状態に依らず 1 行に 1 つ、
     `unit <名> <kind> <group> <UnitFileState> <ActiveState>` の 6 語で並べ、最後に `end <行の数>` を置く(第 28 版。
     第 27 版は「止めて後で起こし直す unit」と書いていたが、シェルは止まった `@default` も disable の相手として
     読み、記録された unit が出力にあることも確かめるので、全部を出す。第 27 版への Claude のレビューの中 2)。
     名は unit の `Id` で、同じ名は 2 度出さない。出力に名がある unit は、そのストアをこの回の検めが見たことを意味する。kind は `timer`・
     `oneshot`(`Type=oneshot` で `RemainAfterExit=no`)・`daemon`(`Type=oneshot` でない service)である。`Type=oneshot` で
     `RemainAfterExit=yes` の数えた unit は名を言って断る(第 30 版。第 29 版への Claude のレビューの低 1。その形は
     MainPID が 0 のまま active になり、命令の起きたかの確かめが MainPID の 0 を起きていないマークとして読むので、
     起こし直しが確かめに通らない。install はこの形を描かず、vega の `uniqnode-*` にも無い。2026-10-01 に
     `systemctl show -p Type -p RemainAfterExit` で確かめた。確かめの側を緩めるより断る方が小さい。起こす依存の先の
     wg-quick@wg1.service はこの形だが、数えた unit でなく、命令は起こし直さない)。group は `default`(`@default` の serve・viewer・
     backup の timer)・`legacy`(旧い名の serve・viewer・backup の timer)・`other`。名は
     `uniqnode-[A-Za-z0-9@._:-]+\.(service|timer)` に限り、道は標準出力に出さない(シェルで道を読み分けない)。
     命令は、各検めの後に、起こす記録のある unit(状態の全部と、展開した後は旧い名の 3 つ)が出力に全部あることを
     確かめ、無ければ起こさずに止まる(第 28 版。検めの側も `--state` の記録を数えられなければ断るので、両側で閉じる)。
     終了コード: 0 は通る、3 は保留のストアがある(他は全部 0)、4 はどのストアも 1、2 は使い方の誤り(S1d より前の
     版はこの命令を知らず、`run` の末尾の `usage()` で 2 になる)、1 はその他の断りで、理由を標準エラーに言う。
     重なったときの順(第 29 版の低 5): 使い方の誤りなら 2。そうでなく、unit・依存の先・プロセスの断りが 1 つでも
     あれば 1。そうでなくストアの答えだけなら、全部が 1 で 4、1 が 1 つでも混ざれば(3 と一緒でも)1、3 があり他が
     全部 0 なら 3、全部 0 なら 0。3 と 1 が混ざるときを 1 にするのは、3 の戻し方(ホストの再起動)では 1 の理由が
     解けず、どちらにしても操作者が 1 を直してから打ち直すからである。標準エラーには、どの形でもストアごとの 0・3・1 を
     全部言う。
     読むだけで、unit の稼働と enable・ストア・マークのどれも変えない(`LoadUnit` は systemd に unit を読み込ませるだけ)。
     版の確かめ(第 29 版。第 28 版への Claude のレビューの中 3): `uniqnode legacy-rollback-preflight --probe` は何も
     読まずに標準出力へ `legacy-rollback-preflight 1` の 1 行を出して 0 で終える。S1d より前のバージョンは使い方の誤りの 2 で
     終えるので、命令のやめる道の 3 は、共有のバイナリがこの答えを返すことで S1d 以後と確かめる。検め手の有無に
     依らず毎回求め、検め手のファイルがあるときは、加えて共有のバイナリがそれとバイト列で同じことを求める(第 30 版。
     第 29 版への Codex のレビューの中 3。第 29 版は検め手のファイルがあれば一致だけで通し `--probe` を省いたが、本体は
     置いてあった検め手を検めに落ちても残すので、ファイルがあることは採ったことを意味せず、命令を知らない版の候補と
     共有のバイナリが同じなら、やめる道がその版で起こし直しえた)。採ったかの記録とバイナリの sha256 を状態に残す案は
     採らなかった: やめる道に要る性質は「保留を守る S1d 以後の版」で、それは `--probe` が毎回確かめる。採ったことが
     確かめていたのは、その回の systemd の形に検めが 0 を返したことで、バイナリの性質ではない。
     検め手の採り方(第 28 版。第 27 版への Codex のレビューの中 3): 命令は、置いてあった検め手か今の共有のバイナリの
     写しを候補とし、最初の検め(`--stage running`)が 0 で終わって出力が読める形のときだけ採る。`--stage running` は
     保留を判定しないので、正しい検め手の答えは 0 か断りしかない。2 でないこと(126・127・sudo の失敗・シグナルも
     当たる)を確かめとは扱わない。採ったときは検め手の sha256 と mtime を記録へ出し、今の共有のバイナリと
     バイト列が違えばそう言って止まる(前の回が既に退避のものへ差し替えた後は比べない。第 29 版の低 2)。検め手は、vega で最後に打った install と同じコミットのビルドで
     なければならない(やめる道の 1 はそれを共有のバイナリにデプロイし、2 の install もそのコミットの checkout から打つ
     ので、install の描いた unit とバイナリの版が食い違わない)。命令が検め手を写す・置かせる案内の字句もこれを言う。
   - コスト: 同じブートの中で serve が SIGKILL・OOM・異常終了で落ちると、I/O の誤りが無くてもホストを
     再起動するまで書けない状態で起きる。systemd の stop と restart を無事な終わり方にするため、unit
     に `ExecStop=`(主の口へ `POST /v1/admin/shutdown` を送り、終わりを待つ)を足す。今の serve は
     SIGTERM を扱わないので、これが無いと stop のたびに `Running` が残る。上の (c) で serve が SIGTERM を
     受けるようになれば、ExecStop が主の口に届かないとき(API_AUTH の判定の枠が塞がっている、など)も
     systemd の SIGTERM が無事な終わり方を通す。ExecStop は結果を journal に残す第一の道として置き続ける。
     `TimeoutStopSec` を過ぎて SIGKILL になった形は、書けない状態で起きる(安全な側)。
   試験は、実際の unit での stop と start で書けるまま起きること、SIGKILL の後に同じ boot_id で書け
   ない状態で起きること、boot_id が違えば普通に開くこと(boot_id の読み口は debug ビルドで差し替え
   られるようにする)、`Running` を書けないときに書けない道で開いて読み出しが答えること(鍵が確定して
   いないストアでは開くことが失敗すること)、Io の後の shutdown でマークが
   `Io` のまま残ること、NoSpace の後に serve を再起動すると書けること、検めを通らないマークがホストの
   再起動(boot_id の差し替え)の後も保留のままで release-hold で戻ること、MCP の Local の `exec` に
   よる差し替えの後に書けるまま起きることと、`exec` の失敗の後に `Running` を書き直すまで書き込みが
   断られること、`NoSpace` の更新の失敗を 3 通り(`fdatasync` だけの失敗・`Running` が残る・検めを
   通らない)に注入して、それぞれ上の期待値になること、shutdown と query の保存・
   health・他の書き込みの要求を競わせて `Clean` の後に持続的な書き込みが走らないこと、release-hold が
   開いているストアでは断られることを見る。CLI の sync を相手に繋がらない形で失敗させて終了コード 1
   で終えた後、同じ boot_id で開き直すと書けるまま開くことも見る。加えて、マークの部分書き込み・sync の失敗・更新の途中の
   停止(注入)の後の開く道が、読み直したマークに従うこと(検めを通る `NoSpace` なら書ける、`Running`
   か検めを通らないマークなら書き込みを許さない)、`Running` を書いた後の recover・
   開くときの sync のそれぞれの失敗(注入)の後に、同じ boot_id の再試行が書けない道で開くこと、
   `node_key` の作成の失敗(注入)の後は同じ boot_id の再試行が開くことを断り、release-hold の後に
   開けること、CRC の合わないマークが Io に扱われること、書けない
   道で開いたとき削除・切り詰め・sync の呼び出しが 0 回であること、書き込みと sync が失敗し続ける
   注入の下でも同じブートで status と既存のデータの読み出しが答えることを見る。
   空きを足しても自動では戻らない(プロセスの中では末尾の健全さを言えないため)。
6. serve は終了しない。検索と読み出しは答え続け、書き込みだけが断られる。終了して systemd の
   Restart=on-failure に開き直させる案は採らない: 空きが無いままなら再起動の輪になり、読み出しも
   止まる(FEED の Claude N2・N3)。

## 命令ごとの開き方

2026-10-25 の注: ストアのロックは抽象名前空間の unix socket から、データのディレクトリの `lock` ファイルへの
flock に替わった(node/src/store.rs の acquire_lock)。このセクションと「段取り」の、ロックの socket で accept の輪を回して
境界を答える形と、backup が写し先の `lock_address` の名で socket を束縛する形は、その socket が無くなったので、
この計画の範囲を絞り直すときに作り直す。

「書く CLI」がどれかを、名前でなく実際にストアを変えるかで決める(第 14 版への Claude のレビューの中 3)。
今の main.rs は `open`(無ければ初期化)と `open_existing`(在るストアだけ)を分けている(667〜681
行付近)が、この分け方は書くかどうかと一致しない: gc の CLI は `open_existing` で開いて書き(1645 行
付近)、fsck・status・get・refs と backup の写し先の検め(backup.rs の 226 行付近の `verify_copy`。
install の確認も同じ関数)は、`Store::open` の recover で削除・切り詰め・sync をする。S1 の後は次の
表のとおりにする。

| 命令 | 今の開き方 | S1 の後 |
|---|---|---|
| serve、mcp の Local(`--serve-url` なし) | `Store::open` | マークの手順(書ける道か保留) |
| init・put・set-ref・pin・correct・ingest(道と URL)・ingest-annotations・fetch・sync・flood | `open` | マークの手順 |
| ingest-git | `open`(`--serve-url` なら開かない) | マークの手順(`--serve-url` なら開かない) |
| gc | `open_existing`(書く) | マークの手順(在るストアだけ) |
| status・get・refs・fsck | `open_existing`(recover が削除・切り詰め・sync をする) | 読むだけの走査 |
| embed | `open`(ストアは読むだけで、書くのは derived/ のベクトルの控え) | 読むだけの走査(在るストアだけ) |
| backup の写し先の検め(`verify_copy`) | `open_existing`(写し先の尻切れを切り詰める) | 読むだけの走査 |
| hold-status | (無い) | `Store::open` を呼ばない。ストアのロックを取ってマークを読むだけで、走査・`mkdir`・tmp/ の片付け・削除・切り詰め・sync をしない |
| release-hold | (無い) | `Store::open` を呼ばない。ストアのロックを取ってマークを読み、`Clean` に書き換える(マークの `pwrite` と `fdatasync` だけ)。走査・`mkdir`・tmp/ の片付け・削除・切り詰めをしない |
| mcp の Forward、viewer、install | 開かない(install はロックを探るだけ) | 開かない |

読むだけの走査は、方針 5 の書けない道と同じ関数で、ストアのロックは取る(serve と同時に走らない今の
形を保つ)が、マークを読み書きせず、`mkdir`・tmp/ の片付け・削除・切り詰め・sync を一切しない。保留の
ストアにも答える。init と status は今 1 つの腕(main.rs の 1382 行付近)なので分ける。backup の
`torn_tails_cut` は、ファイルが縮んだかではなく、走査の有効な長さとファイルの長さの差から出す(写し先の
アクティブのセグメントは次回の backup が丸ごと写し直すので、切り詰めなくてよい)。

hold-status と release-hold の行は第 21 版への Codex と Claude のレビュー(Codex 低 7・Claude 低)で足した。
どちらも、ストアでない道(`open-marker` も MANIFEST も無いディレクトリ、無い道)では何も作らずに理由を言って
1 で終える(初期化しない)。今の `open_existing` は `Store::open` を経て recover するので、それに載せると
読むだけの照会が尻切れを切り詰め、tmp/ を片付けてしまう。

S1c の範囲は操作者の裁定待ち(A 現案 / B 縮小(推奨)/ C 外す)。B は、backup が写し元の `open-marker` を読み、
`Clean` か生きた持ち主のときだけ写して他は断り、写し先は平らな形のまま置き、写す窓の中で起きた Io は既知の限界と
する形である。このセクションの (1)〜(3) と、完了条件・段取りの S1c の項は第 20 版のまま置き、裁定の後に改める。

裁定の後に扱う指摘(第 20 版への Codex と Claude のレビューのうち、S1c だけに当たるもの):

- 戻す道(Codex 中 3): 世代から通常のストアへ戻す具体的な命令と、node_id・ref を保った serve の起こし直しの試験が無い。
- `current` とロック(Codex 中 2): backup は `<写し先>` のロックを取るが、検める側は canonicalize した `gens/<世代名>` の別のロックを取るので排他にならない。
- 世代の形の `node_key` の検め: 世代を検め・戻すときに `node_key` を確かめる手順が無い。
- install の fsck: install の確認(`verify_copy`)を世代の形の写し先へ当てる手順が決まっていない。
- hard link と fsck の赤: link で入れた pack の検めが赤になったときの扱いが無い。
- thread_local: debug の口の差し替えをスレッドごとに持つか(thread_local)の扱いが決まっていない。
- 開く途中の Persistent の timer: 起動の直後に `Persistent=` の timer が serve の開く途中に backup を走らせ、`opening` で断られ続ける形の扱い。
- 平らな形の残骸: 残骸として消すものの一覧と、平らな形から世代の形への移行が途中で止まったときの扱い。
- reflog の縮みの検め(Codex 中 4、Claude 中 4): 物理長でなく走査で検めた有効な長さで比べ、尻切れを含む世代から写し元の recover を経る連続の backup の試験を足す(B でも縮みを見るなら同じ直しが要る)。
- accept の輪(Codex 中 5): 接続ごとに停止の要求を見て、1 度の起こしでの accept の件数に上限を置き、接続を送り続ける間の解放の試験を足す。
- 照会する側の uid の検め(Claude 低 1、(1) の照会の段落): `SO_PEERCRED` の uid の検めの扱い。
- GC の後の pack 2(Codex 低 6): 完了条件の「pack 2 の中身が、どの停止点の後も読める」は GC の後には強すぎる。選ばれた世代の根から辿れるものの保存で判定する。

backup の写し元の検め(第 17 版への Claude のレビューの中 4): backup は写し元をストアのロックなしに生の
ファイルとして写す(backup.rs の 233 行付近)。保留や実行中の Io の後には、sync していない完全な
レコード R が page cache にだけ在りうるので、それを写すと、写しが R を持ち、ピアは同じ seq の R′ を持つ
という割れを、写しから戻したときに持ち込む。

第 18 版の「写す前と後にマークを読んで検める」形は捨てた(第 18 版への Codex と Claude のレビュー)。serve が
レコード R を書き終えて sync している最中に backup が R を写して後の検めまで済ませると、その時点のマークも
持ち主も正常な `Running` なので採られ、その後に sync が失敗して R が切り詰められると、採った写しにだけ R が
残る(Codex 高 2)。また後の検めで断っても、今の backup.rs は写しを写し先の packs/ へ rename 済み(104・147 行
付近)で、旧 pack の削除も MANIFEST より前に済ませている(260 行付近)ので、「その回を採らない」つもりで前回の
正常な写しまで壊していた(Codex 高 3、Claude 中 2)。所有者の照会も、accept しないロックの socket に繋ぐだけ
だったので、未 accept の接続が backlog を埋めた(Codex 中 5)。S1 では次の 3 つに組み直す。

(1) 永続化済みの境界を持ち主から受け取る。手綱の答えの写しは「永続化済みの境界」を持つ: 封印済みの pack と
reflog の番号の一覧、アクティブの pack の番号と長さ、reflog の各セグメントの番号と長さ。`append_durable` は、sync
(と新しいセグメントなら親の sync)が成功した後、書き込みの番を返す前に、答えの写しの `Mutex` の中でそのセグメントの
長さを進める(境界だけを変えるこの更新は、手綱の `Mutex` を取らずに答えの写しの `Mutex` だけを短く取る)。封印と
GC の C-3 は、MANIFEST の書き込み(rename の後のディレクトリの sync まで)が成功してメモリを進めた後に一覧を進める。
したがって境界の内側のバイトは、全部 sync の成功を見た追記のもので、後の失敗の切り詰め(`set_len(書く前の長さ)`。
書く前の長さは境界以上)も recover の切り詰めも届かない。
境界は開き終えるまで持たない(第 19 版への Claude のレビューの高 1): ロックを取った時点の答えの写しは、開き方が
`opening` で、境界は空ではなく「無い」。書ける道は、recover と 1a の開くときの sync が済んだ後(書き込みの受け付けの
直前)に、recover の結果(MANIFEST の封印済みの一覧と、切り詰めと sync の済んだアクティブの pack と reflog の各
セグメントの長さ)から境界を初めて作り、同じ `Mutex` の中で開き方を `write` にする。保留と読むだけの走査は境界を
作らず、走査を終えてから開き方を `hold`・`readonly` にする。第 19 版では開き終える前の境界が決まっておらず、recover の
最中に accept の輪が空の境界を答えうるので、backup が空のストアを公開して写し先の pack を全部消しえた。
境界は、ロックの socket に accept の輪を置いて答える。ストアのロックを取ったプロセス(書ける道・保留・読むだけの
走査のどれも)は、ロックを取った直後に、ロックの `UnixListener` を持つ小さなスレッドを 1 本置き、繋いできた接続を
1 本ずつ accept する。accept した接続の `SO_PEERCRED` の uid が自分の euid か 0 のときだけ、1 行の答え(形の版、pid、
nonce、開き方: `opening`・`write`・`hold`・`readonly`、`write_failure` の kind か none、`write` のときだけ上の境界)を
書き込みの期限(1 秒)つきで書いて閉じ、それ以外の相手には何も書かずに閉じる(第 19 版への Claude のレビューの低 8。
抽象名前空間の socket には権限が無いので、誰でも繋げる)。答えを作るときは答えの写しの `Mutex` を短く取るだけで、
手綱の `Mutex` もストアのロック(`Mutex<Store>`)も取らない。これで install の探りを含む全ての接続が accept されて
閉じられ、backlog が溜まらない(第 18 版への Codex のレビューの中 5)。
輪の止め方は listener の `shutdown` に頼らない(第 19 版への Claude のレビューの低 10。AF_UNIX の listener への
`shutdown` が、塞がった accept を起こすとは限らない): listener を非ブロックにし、輪は listener の fd と、起こし用の
`UnixStream::pair()` の片方を `extern "C"` の `poll` で待つ(依存を足さない)。listener が読めるになったら `EAGAIN` まで
accept を回す。ロックを放すときは、起こし用のもう片方へ 1 バイト書き、輪のスレッドが listener を閉じて終わるのを
join で待ってから戻る(輪が fd の複製を持ったままロックが残る形を作らない)。
照会する側(backup)は、非ブロックの connect と全体の期限(5 秒)を持つ: `EAGAIN`(backlog が満ちている)は
100 ms おきに期限まで繋ぎ直し、`ECONNREFUSED` は持ち主が無いと判定し、繋がったら `SO_PEERCRED` の uid が
自分の euid と同じことを確かめてから(違えば名を横取りされている。API_AUTH の「既知の限界」)、残りの時間を
読みの期限にして 1 行を読み、答えの pid が `SO_PEERCRED` の pid と同じことを確かめる(違えば理由を言って断る。
第 19 版への Claude のレビューの低 8)。期限を過ぎたら理由を言って 1 で終える(S1c より前のバイナリで走る serve は
accept しないので、ここで断る。serve を S1c のバイナリで起こし直せば戻る)。uid の食い違いの試験に root が
要らないように、debug ビルドだけが読む環境変数で、照会する側が期待する uid と、輪が「自分の euid」とみなす uid を
差し替えられるようにする(第 19 版への Claude のレビューの低 13)。

(2) 何をどこまで写すかを決める。
- 持ち主が `opening` で答えたとき: 写さずに理由(持ち主が開いている途中で、境界がまだ無い)を言って 1 で終える
  (第 19 版への Claude のレビューの高 1)。timer の次の刻みか、手で打ち直す。
- 持ち主が `write` で答え、`write_failure` が無いか NoSpace で、答えの nonce と pid が写し元の `open-marker` の
  ものと一致するとき: マークは検めを通る同じ boot_id のもので、状態は、`write_failure` が無ければ `Running`、NoSpace なら
  `NoSpace` か `Running`(`NoSpace` の更新が失敗して `Running` が残った形。方針 5 の 3 通りのうち検めを通る 2 つ)を
  認める(第 19 版への Codex のレビューの中 4、Claude のレビューの低 5。第 19 版は `Running` だけを求めたので、障害の
  処理を正常に終えてマークを `NoSpace` にした serve ほど写せなかった)。答えの境界のとおり写す。封印済みの一覧の pack は
  丸ごと(不変)、アクティブの pack と reflog の各セグメントは境界の長さまで(ファイルがそれより長くても、
  その先は読まない)。写し先の MANIFEST は、写し元の MANIFEST のバイト列ではなく、答えの封印済みの一覧から
  ストアと同じ直列化の関数で作る(照会と MANIFEST の読みの間に封印が進んでも食い違わない)。写す途中で GC の D が
  答えにある封印済みの pack を消していたら、写しは誤りで終わる(今と同じく次の回に回る)。境界の内側は写す
  途中に持ち主が替わっても変わらないので、写した後の検めは要らない。
- 持ち主が `hold` で答えたとき、`write_failure` が Io のとき、nonce か pid がマークと食い違うときは、写さずに
  理由を言って 1 で終える(保留の serve のメモリの表は sync していないものを含みうる)。
- 持ち主が無い(`ECONNREFUSED`)か `readonly` で答えたとき(読むだけの走査がロックを持つ間は書き手は開けない):
  マークが、書ける道がそのまま開いてよい形(マークが無い、`Clean`、boot_id の違うマーク、同じ boot_id の `NoSpace`)の
  ときだけ写し、同じ boot_id の `Running` と `Io`、検めを通らないマークは断る。写す長さは、写し始めに各
  ファイルを開いて fstat した長さまでとする。写し終えた後にマークのバイト列を読み直し、写し始めのものと
  1 バイトでも違えば(書き手が開いて `Running` を書いた。書き手はストアを変える前に必ずマークを書き、開くたびに
  nonce が替わるので、開いて閉じただけでも違う)、その回の写しを採らない。マークが無いストアは、写し終えた後も
  マークが無いことを求める。
- 写し先より短い reflog は、どの形でも断る(第 19 版への Claude のレビューの高 1): 写し先の現在の世代((3))の
  reflog の各セグメントについて、今回写す範囲(境界か fstat の長さ)に同じ番号のセグメントがあり、その長さが写し先の
  ファイルの長さ以上であることを求める。欠けているか短ければ、写さずに理由を言って 1 で終える。reflog は縮まない
  ので、短い範囲は別のストアか壊れた答えであり、それを公開すると応答済みのレコードを写し先から消す。
- backup がマークを読むのはストアのロックを持たずに行うので、書き手の 1 回の `pwrite` と重なって裂けた中身を読みうる
  (第 19 版への Claude のレビューの低 11)。CRC が合わなければ 10 ms 後に 1 度だけ読み直し、2 度目も合わなければ
  検めを通らないマークとして扱う。写し終えた後の読み直しも同じ規則で読み、検めを通ったバイト列を写し始めのものと
  比べる(2 度とも CRC が合わなければ、変わったものとしてその回を採らない)。

(3) 写し先を世代のディレクトリで持ち、完成した世代へ `current` を 1 回の rename で切り替え、古い世代は切り替えの
後に消す(第 19 版への Codex のレビューの高 1、Claude のレビューの高 2)。
第 19 版の形(stage のセグメントを写し先の packs/・reflog/ の同じ名へ 1 本ずつ rename してから MANIFEST を rename
する)は捨てた。前回が「封印済み {1}、アクティブ 2」、今回が「封印済み {1,2}、アクティブ 3」のとき、pack 3 を rename
した後・MANIFEST の前に落ちると、写し先を開いた recover(store.rs の 630〜641 行付近)は pack 2 を「MANIFEST に無く
最後でもない」として消し、前回の ref が指すオブジェクトが失われた。rename の順を並べ替える案(旧アクティブを
写し終え、途中の MANIFEST を挟み、残りの封印済み、新しい MANIFEST、アクティブ、reflog の順)も検めたが、1 回に封印が
2 本以上進む形、GC の新 pack(中身が全部前の pack の重複に見えると recover が消す。store.rs の 680 行付近)、reflog の
セグメントの規則のそれぞれについて、全ての停止点で recover が何を消すかを示し続けることになる。世代の形なら、
recover が開く世代は常に検め済みの完全な 1 組で、公開の途中の姿を recover に見せる瞬間が無い。こちらを採る。
写し先の形: `<写し先>/current` は `gens/<世代名>` への相対の symlink で、各世代 `<写し先>/gens/<世代名>/` はストアの
形(MANIFEST・packs/・reflog/・設定のファイル)をそろえた完全な 1 組である。世代名は `g-<UTC の時刻>-<backup が
/dev/urandom から読む 16 バイトの hex>` とし、写し元の nonce は使わない(第 19 版への Claude のレビューの中 3)。
戻すとき・検めるときは `current` の指す世代を使う。戻すときは世代を hard link でなく写す(世代の封印済みの pack は
他の世代と inode を共有しうるので、その場で開いて recover に書かせない)。
手順:
- 写し先のロック(第 19 版への Codex のレビューの高 2、Claude のレビューの中 3): backup は最初に、写し先の
  ディレクトリ(`<写し先>` 自身)の `lock_address` の名で抽象名前空間の socket を束縛し、終わるまで持つ(ストアの
  ロックと同じ関数と名付けなので、写し先を誰かがストアとして開いている間も断る)。束縛できなければ(`EADDRINUSE`)、
  別の backup か写し先を開いたプロセスがいるので、何も触らずに理由を言って 1 で終える。これで、既存のファイルの
  再利用の判定から公開と古い世代の削除までを、1 つの backup だけが行う。今の backup.rs(233 行付近)はコピーの
  全体をロックせず、境界の古い backup A と新しい B が並んで走ると、B の公開の後に A が自分の一覧に無い pack を消して
  B の写しを壊しえた(両方の stage の fsck が通っていても防げない)。このロックは照会に答えない(写し先の持ち主を
  調べる道は束縛の成否だけで、繋いでくる者はいない)。
- 片付け(第 19 版への Claude のレビューの低 7): ロックを取った後、`<写し先>/tmp/stage-*` と `tmp/current-*`、
  `gens/` のうち `current` の指さない世代を消す(前の回が公開の前か、古い世代を消す前に落ちた残骸)。`current` が
  在るのに写し先の直下に残る平らな形のストア(S1c より前の backup が作った MANIFEST・packs/・reflog/・設定)も、
  切り替えの後に落ちた残骸として消す。
- 段取り: 新しい世代を `<写し先>/tmp/stage-<backup の乱数>/` に作る。今回写すセグメントと設定はそこへ写して
  `sync_all` する。封印済みの pack は、写し先の現在の世代(`current` の指す世代。世代がまだ無く平らな形のストアが
  あればそれ)の MANIFEST に封印済みとして載っていて、ファイルの長さが写し元の同じ番号の封印済みの pack の長さと
  同じときだけ、そこから hard link で入れる(第 19 版への Claude のレビューの低 6。前回アクティブだった pack や長さの
  違うものは写す)。`link` が `EPERM`(`fs.protected_hardlinks` の下で、ファイルの持ち主が backup の利用者と違う)か
  `EXDEV` を返したら写す。MANIFEST は答えの封印済みの一覧から作る((2) のとおり)。stage の packs/・reflog/・stage
  自身を sync する。
- 検め: stage を読むだけの走査で開いて fsck し(今の `verify_copy` と同じ検め)、(2) の後の検め(持ち主の無い形の
  マークの読み直し)も済ませる。どれかで断ったら stage を消すだけで終える。`current` にも現在の世代にも一度も触れて
  いない。
- 公開: stage を `gens/<世代名>` へ rename して `gens/` と `tmp/` を sync する → 新しい symlink を
  `<写し先>/tmp/current-<乱数>` に作り、`<写し先>/current` へ rename し(symlink の置き換えは 1 回の rename で原子的
  である)、`<写し先>` と `tmp/` を sync する。この rename が唯一の公開の点である。
- 後始末: `current` の指さない世代(前回の世代)と、平らな形の残骸を消し、`gens/` と `<写し先>` を sync する。
落ちたときの形: 公開の rename の前なら `current` は前回の世代を指し、前回の世代のファイルには何も書いていない
(hard link は中身を変えず、前回の世代のアクティブの pack は写すだけで link しない)。rename の後なら `current` は検め
済みの今回の世代を指す。どちらでも `current` の指す世代は完全な 1 組で、そこを写して開いた recover が消すものは、
その世代が写し元のストアで持っていたのと同じ残骸だけである。残った stage と世代は、次の回の片付けが消す。
backup.rs の冒頭の「残骸の削除は MANIFEST を置く前」と docs/mop/BACKUP.md の同じ規則・戻し方・写し先の形は、
この形へ改める(S1c で一緒に直す文書)。install の確認(`verify_copy`)も `current` の指す世代を検める。

## 外から見える形

- `StoreError::WritesDisabled(WriteFailure)` を足す。HTTP では 503、本文は
  `{"error":"writes disabled (<kind>): <理由>; <5 の案内>","writes_disabled":{"reason":…,"op":…,
  "kind":"no_space"|"io","since":…}}`。案内を `error` の文字列そのものに入れるのは、MCP の Forward が
  応答の `error` だけを写す(mcp.rs の 1268 行付近)ので、そこで落ちないようにするためである。変換は
  api.rs の `store_error_response` の 1 箇所で、主の口・読み口の書く口(`--agent-writable`、グラフの
  書く口)・MCP(Local は api の関数を直接呼び、Forward は serve の 503 を受ける)が同じ変換を通る。
  `POST /v1/sync` は今 sync.rs の 393 行付近でストアの誤りを一律 500 にしているので、
  `SyncError::Store(WritesDisabled)` を同じ変換へ寄せる(Codex 中 4)。ただし今の sync は、差分が無い
  か必要なオブジェクトが揃っていれば取り込みを呼ばずに 200 を返す(sync.rs の 104・365 行付近)ので、
  変換だけでは 503 にならない。判定は、HTTP の `POST /v1/sync` と CLI の `uniqnode sync` が共に呼ぶ
  `sync_from_peer` の先頭に置き、`writes_disabled()` なら差分を見る前に `SyncError::Store(WritesDisabled)`
  を返す(HTTP は 503、CLI は理由を言って終了コード 1。今の CLI は HTTP の道を通らず main.rs から
  `sync_from_peer` を直接呼ぶため、入口を 1 つにする。第 14 版への Codex の再レビューの中)。周期の同期は、
  呼ぶ前に同じ判定を見て黙って 1 回飛ばす(記録は遷移の 1 行だけ)として区別する(第 13 版への
  Codex の再レビューの中 2)。
- `/v1/status` に `writes_disabled`(null か上の形)を載せる。FEED の `GET /v1/feeds/{c}` も同じ形を
  写す。健全性の集計にも 1 項目足す(遷移で 1 度だけ記録。should/0129)。
- serve の記録に、入ったときに 1 行残す(`uniqnode: store: writes disabled: …`)。
- `Store::writes_disabled()` を公開し、ストアの外から周期的に書くもの(health.rs の保持表明、
  sync.rs の取り込み)は、書けない間は書かずに飛ばす。飛ばしたことは、入った遷移の 1 行と status が
  示すので、周期ごとには記録しない。
- CLI(`uniqnode ingest` などストアを直接開くもの)は、誤りを言って終了コード 1 で終える。
- `export_ref_records` は、全ての署名者について `seq <= signer_last_seq[signer]` に絞る(応答して
  いない 1 本をピアへ流さない。複製で受けた他の署名者のレコードも、追記の成功の後にメモリへ適用する
  ので同じことが起きる。Codex 低 6)。この絞りが効くのはメモリの表が sync の済んだ分だけのときで、
  保留で開いた serve は複製の口そのものを 503 にする(方針 5。第 14 版への Claude のレビューの高 1)。

## 関連して直すもの

- 書き込みの口を寄せる: 3 つの呼び手が `append_record` を直接呼ぶのをやめ、`Store` のメソッド
  `append_durable(&mut self, path, payload)` を通す。MANIFEST と `gc_commit` のファイル操作は、同じ
  `write_failure` を立てる小さな包み(`self.durable(|| …)`)を通す。
- `atomic_write` の tmp 名を呼び出しごとに一意にする(`write-<pid>-<単調増加の数>`)(欠陥 6)。
- 失敗の注入(外部の crate を足さない): gc.rs の `UNIQNODE_GC_CRASH_AFTER` と同じく、
  `cfg(debug_assertions)` のビルドだけが読む環境変数 `UNIQNODE_APPEND_FAULT=<種類>:<何回目>` を
  `append_durable` と包みが見る。release には入らない。実プロセスの serve を立てる node/tests の
  api 系のテストから使える。種類は次の 10 個:
  - `before`: 1 バイトも書かずに誤り(errno は EIO)。
  - `torn:<n>`: n バイトだけ書いて誤り(errno は ENOSPC。切り詰めが成功するので kind は NoSpace)。
  - `sync`: 全部書いてから sync の位置で誤り(切り詰めは成功させる)。
  - `sync-keep`: 全部書いてから sync の位置で誤り、切り詰めも失敗させる(完全な 1 本がディスクに
    残る。方針 4 の「最大 1 レコード違いうる」を作る)。
  - `manifest`: 次の `write_manifest` の rename の前で誤り。
  - `manifest-dirsync`: rename の後のディレクトリの sync で誤り(MANIFEST は新しい中身になる)。
  - `dirsync`: 新しいセグメントを作った追記の、親ディレクトリの sync で誤り。
  - `nospace-sync`: sync の段で ENOSPC を返す(kind が Io になることを見る)。
  - `crash-before-dirsync`: 新しいセグメントの最初の追記の、ファイルの sync の後・親の sync の前で
    プロセスを abort する(開く道のディレクトリの sync を確かめる)。
  - `gc-dirsync`: GC の D の最後の packs/ のディレクトリの sync で誤り(第 14 版への Claude の
    レビューの中 4)。
  ストアの層のテストは、同じ注入をプロセスの中の `#[doc(hidden)]` のメソッドでも掛けられるように
  する(tests/gc.rs と同じ形)。

## やらないこと

- 書き込みのやり直し(再試行)。やり直しても、前の失敗の後の末尾の健全さは言えない。
- 1 要求の中の複数の書き込みの原子化(文書 1 本の取り込みは、チャンクのオブジェクトを何本も
  置いてから ref を 1 本書く)。途中で書けなくなれば、置いたオブジェクトは孤児として残り、
  次の gc が回収する。複数の ref にまたがる原子性が要るのは FEED だけで、それは FEED.md の pending の
  規則が持つ。
- 導出データ(ベクトルの控え embed.rs)の追記は、壊れても作り直せるので対象外。運用の記録
  (log.rs)は作り直せない履歴だが、失ってもストアの整合性には響かないので対象外とする(Codex 低 7)。

## 完了条件(テストで固定する)

- `before`・`torn`・`sync` を、reflog の追記と pack の追記のそれぞれに、実プロセスの serve で掛ける。
  どれでも、失敗した要求は 5xx、その後の書き込み(admin/gc を含む)は全部 503 と理由で断られ、
  読み出し(文書・検索)は答え続け、`/v1/status` の `writes_disabled` が kind を持つ。
- 注入の前に 200 を返した書き込みは、ストアを開き直した後に 1 つも消えていない。
- `sync-keep` の後に開き直すと、残った 1 本が適用され、応答済みのものは欠けず、自分の署名の seq に
  重なりが無い。`export_ref_records` は書けない間、その 1 本を返さない。
- pack の `torn` の後、同じプロセスの中で既存のオブジェクトの読み出しが正しい中身を返す(offset の
  ずれた索引項目が生まれない)。
- `manifest` を封印に掛けると、メモリの `sealed_packs` が進まず、書けない状態に入り、開き直した
  ストアが一貫している。`gc_commit` の C-2 の後と C-3 に掛けても、開き直した後に失われる
  オブジェクトが無い(tests/gc_crash.rs と同じ検め方)。
- GC の B の途中の tmp の書き込みの失敗と、D の削除の失敗は、書けない状態を立てない。D の packs/ の
  sync の失敗(`gc-dirsync`)は、kind が io・op が DirSync の書けない状態を立て、マークが `Io` になる
  (第 14 版への Claude のレビューの中 4)。
- `manifest-dirsync` を封印と `gc_commit` の C-3 に掛けて開き直しても、応答済みの ref から辿れる
  オブジェクトが全部読める。
- `torn` の ENOSPC は kind が no_space、`nospace-sync` と `sync` と `dirsync` は io になり、503 の本文と
  MCP の誤りの文に案内が載る。`POST /v1/sync` も、差分が無いときを含めて 503 を返し、CLI の
  `uniqnode sync` も差分が無いときを含めて理由を言って終了コード 1 で終える。
- 複製の受け側(`ingest_ref_record`)に `sync-keep` を掛けると、`export_ref_records` はその 1 本を返さない。
- 書けない状態に入れた最初の要求そのものが 503 と案内を返す。
- kind が Io の状態で serve だけを起こし直すと、書けない状態で開く(`open-marker` が効く)。
  boot_id が変わった後か、release-hold の後は書ける。
- install が足りない経路を作ってインストールするとき、作った各要素の親が serve の起動より前に sync される。
- 書けない状態で、手元に無いオブジェクトを取りに行く `POST /v1/query` は 503 と案内を返し、
  `stored: true` を言わない。手元に在るものの query は答える。取得の途中で書けない状態になったとき、
  `wait:true` は 503、`wait:false` は状態の取得が理由と案内を返す。
- 前の install を `mkdir` の後・親の sync の前で中断させてから install を再実行すると、データの
  ディレクトリから根までの全ての名前が serve の起動より前に sync される。
- 書けない状態で、未生成の rendition の GET が写しを返し(保存はしない)、rendition の道の書き込みの
  失敗が 503 と案内になる。
- 新しいセグメントの最初の追記の、ファイルの sync の後・親の sync の前でプロセスを止め(注入の
  `crash-before-dirsync`)、同じ boot_id で起こし直すと書けない状態で開く。boot_id を差し替えて
  (ホストの再起動に当たる)起こし直して追記を続けると、開く道が packs/・reflog/ を sync してから
  書き込みを受け付ける(sync の呼び出しを数える口で確かめる)。
- 開き直したときの `writes_disabled` は、読み直したマークで分かれる: 検めを通る `NoSpace` なら null に
  戻る(マークの更新の `fdatasync` だけが失敗した形も含む)。検めを通る `Io` と `Running`(前のプロセスが
  無事に終わらなかったもの)は、同じ boot_id の間は Io のまま開き、ホストの再起動(boot_id が変わる)
  か、(umount・fsck・mount し直しの後の)release-hold の後に null に戻る。検めを通らないマークは、ホストを
  再起動しても Io のまま開き、release-hold の後にだけ null に戻る(第 13 版への Codex の再レビューの低)。
- 保留で開いた serve は `/v1/replication/signers` と `/v1/replication/refs` に 503 と理由を返す。
  reflog に `sync-keep` を掛けて完全な 1 本を残した後、同じ boot_id で serve を起こし直すと保留で開き、
  別のノードの `POST /v1/sync` でその serve を引いても何も取り込まれない。boot_id を差し替えて開き直すと
  200 に戻る(第 14 版への Claude のレビューの高 1)。
- 塞がったポートへの束縛と、A1・A2 の起動時の断りで serve が終わった後、同じ boot_id で開き直すと
  書けるまま開く(ストアを開く前に断っている)。取り込みの途中の CLI に SIGINT を、serve と MCP の
  Local に SIGTERM を送ると `Clean` を書いて終わり、同じ boot_id で書けるまま開く。ストアを開いた後の
  誤りでの終わり(注入で起こす)も同じ(第 14 版への Claude のレビューの中 1)。
- プロセスの中でストアを落として開き直すと書けるまま開き(Drop が `Clean` を書く)、持続的な書き込みの
  途中で(注入で)パニックさせて落としたストアは、同じ boot_id で保留に開く。子プロセスを SIGKILL・abort
  で落として開き直す既存の試験(tests/crash.rs の 19〜60 行付近の flood の 5 周、tests/gc_crash.rs の
  各相の abort の後の開き直しと、180〜190 行付近の `a_second_gc_finishes_the_job`)は、落とした後の
  開き直しの前に debug の口で boot_id を差し替える(ホストの再起動に当たる)。差し替えない形は、同じ
  boot_id で保留に開くことを見る別の試験にする。boot_id の口は、プロセスの中で開く試験にも効くように、
  debug ビルドだけが読む StoreConfig の欄か環境変数で与える(第 14 版への Claude のレビューの中 2)。
- 保留のストアに fsck・status・get・refs と backup の写し先の検めを当てると、切り詰め(`set_len`)・
  削除・sync・`mkdir` の呼び出しが 0 回で、マークも変わらない。gc の CLI はマークの手順を通る(第 14 版への
  Claude のレビューの中 3)。
- GC の D の最後の sync の競合を、2 つの停止点(debug の口)で試す(第 17 版への Codex のレビューの高 1、
  第 18 版への Codex のレビューの低 9)。停止点 P1 は D が書き込みの番を取る前(unlink の後)、P2 は
  `gc-dirsync` を掛けた sync が失敗した直後・記録の前である。
  - P1 で止めて shutdown(と SIGTERM)を先に通してから D を進める: D は閉じている段を見て sync をせずに
    終わり、マークは `Clean`、`write_failure` は無く、同じ boot_id で書ける道に開く(sync を省いただけで失敗は
    起きていない)。
  - P1 で止めて D を先に進め、P2 で止めてから shutdown を送る: 終わり方は D の番が返るまで待ち、D が
    `write_failure` とマークの `Io` を記録して番を返した後に `write_failure` を見てマークを書き換えない。マークは `Io`、
    shutdown の本文は `"marker":"left"`、同じ boot_id で保留に開く。
  - `gc-dirsync` を掛けずに P1 から D を先に通した形は、マークが `Clean` で書ける道に開く。
- `uniqnode hold-status <dir>` は、マークが無い・`Clean`・boot_id の違うマーク・同じ boot_id の `NoSpace` で 0、同じ boot_id の
  `Running` と `Io`・検めを通らないマークで 3、serve が開いている間は 1 で終わり、どの形でもマークのバイト列が変わらない
  (第 20 版への Codex と Claude のレビューの Codex 高 1)。加えて、reflog と pack の尻切れ・tmp/ の残骸・マークなしを
  含むストアに当てた後、ストアの全部のファイルの集合とバイト列(セグメントの長さと tmp/ の中身を含む)が前と同じで、
  `mkdir`・切り詰め・削除・sync の呼び出しが 0 回である。ストアでない道(空のディレクトリと無い道)では何も作らずに
  1 で終わり、引数の誤り(`<dir>` が無い、余る)は 2 で終わる。release-hold も、ストアでない道では何も作らずに 1、
  マーク以外のファイルの集合とバイト列は前と同じである(第 21 版への Codex と Claude のレビューの Codex 低 7・Claude 低)。
- CLI の名と文書の字句(第 21 版への Codex と Claude のレビューの Claude 中。must/0023): node/tests/repo_hygiene.rs に、
  docs/mop/SYSTEMD.md のコードブロック(操作者に貼らせる命令)の中で `hold-status`・`release-hold`・`legacy-rollback-preflight` を打つ字句が、main.rs の
  使い方に載る命令の名と `uniqnode <command> <data_dir>` の形(`legacy-rollback-preflight` は `<data_dir>` の位置に固定した退避で、`--stage` と `--state` を取る)に一致する(命令の名の前に `store` が無く、`--data-dir` が
  無い)ことを確かめる試験を足す。散文の中の経緯の記述(旧い形の名を挙げる版の行など)は照らさない。使い方の文面は `usage_text` の 1 箇所なので、試験はそれを読んで名を取り出す。
- 戻す前の検め(`uniqnode legacy-rollback-preflight`。第 27 版): systemd の性質と /proc を差し替えられる据え物(unit の
  性質の表、テンプレートと drop-in の現物、退避の `units.tar.gz`、テスト用の /proc の木)の上で試す。install が描いた
  `@default` と graph_a の unit、curl だけを走らせる graph-pull、止まった状態と動いている状態を並べた据え物で 0 を返し、
  標準出力が 6 語の `unit` 行と `end` 行の形で、kind・group・状態が据え物どおりである。次の各形を 1 つずつ足すと、
  理由を言って 1 で終える(保留の判定まで進まず、何も変えない): `EnvironmentFile=` を持つ unit、相対の
  `UNIQNODE_DATA_DIR`、描いたものと違う `WorkingDirectory=`、`RootDirectory=`(と `RootImage=`)、`BindPaths=`
  (と `BindReadOnlyPaths=`・`TemporaryFileSystem=`・`MountImages=`)、`/bin/sh -c` で対象のバイナリを包む ExecStart、
  第 2 引数にデータのディレクトリの無い形で対象のバイナリを走らせる Exec*(`uniqnode-graph-pull` の形の unit を含む)、
  ExecStartPre・ExecStartPost・ExecStop のどれかで対象のバイナリを走らせる install の描かない unit、描いたものと
  違う drop-in が隣にある unit、改行を含むストアの道、symlink を経るストアの道、持ち主が User= と違うストア、読めない
  生きたプロセス(テスト用の /proc で exe を読めなくしたもの。ゾンビとカーネルのスレッドは通す)、cgroup の外で対象の
  バイナリを走らせる mcp の Local、実行ファイルの道の末尾が「 (deleted)」の対象のバイナリを走らせるプロセス(と、
  道が違って inode が同じもの)、退避の `units.tar.gz` と違う旧い名の unit。`--stage stopped` では、動いている unit、
  cgroup の中で対象のバイナリを走らせるプロセスでも 1 で終える。保留の判定は、マークの無いストアと `Clean` で 0、
  同じ boot_id の `Running` か `Io` のストアを 1 つ含むと 3、全部のストアのロックを別のプロセスが持つと 4 で、
  どの形でもマークとストアのバイト列が前と同じである。性質を読む呼び出しの失敗を注入すると 1 で終える(読めない
  ものを通る側に倒さない)。`--stage` の無い形、余る引数は 2 で終える。
  第 28 版で足す形(第 27 版への Codex と Claude のレビュー。これらの据え物は「読み口」の差し替えられる層の偽物で
  与える):
  - 読み込みに依らない数え(高 1): `@default` を止めて disable し、読み込み済みの一覧から消えた据え物で、その
    ストアが同じ boot_id の `Io` なら `--stage stopped` は 3 で終える(数えから漏れて 0 にならない)。tar から展開した
    だけで読み込まれていない旧い名の unit は数えられ、退避のバイト列と比べられる(同じなら出力に `legacy` の行が出て
    0、1 バイト違えば 1)。`--state` の restart に記録されているのに unit のファイルも drop-in も無い名は 1 で終える。
    インスタンスの drop-in だけがあり読み込まれていない `uniqnode-serve@graph_c.service` も数えて比べる。
    `LoadState` が `masked` の unit、`NeedDaemonReload` が `yes` の unit も 1 で終える(低 8)。
  - 許しの一覧(高 2): install が描かない unit の Exec* が、共有のバイナリを呼ぶ包みのスクリプト
    (/usr/local/bin/pull.sh)、`/usr/bin/env uniqnode …`、`/usr/bin/nice`・`/usr/bin/timeout`・`/usr/bin/flock` で
    包んだ形、共有のバイナリへの symlink(道は許しの一覧と違い、realpath は共有のバイナリ)、curl への symlink
    でも inode が違う別のファイルのどれでも 1 で終える。/usr/bin/curl を直に走らせる graph-pull は通る。
    install が描かない unit の cgroup の中で対象のバイナリを走らせるプロセスは、`--stage running` でも 1 で終える。
  - 読み戻しの検め(中 1): drop-in から読み戻した Options が `normalize` に断られる形(不正なインスタンス名、
    `--after` に unit の名でない字句)と、`normalize` を通すと変わる形(`..` を含むか symlink を経る `--bin` やデータのディレクトリ。install.rs の
    `absolute` が canonicalize して変える)は、描き直した
    字句が一致するように作っても 1 で終える。`Environment=PATH=` が `tool_path()` の形でない drop-in と、nft でも
    ufw でもない ExecStartPre を持つ serve も 1 で終える。
  - 出力の形(中 2): 止まって disable された `@default`、動いている graph_a、止まった旧い名の unit を並べた据え物で、
    出力に全部が状態どおりの 6 語の行で 1 度ずつ出る。
  - UnitFileState(低 6): `@default` か旧い名の unit が `enabled-runtime`・`linked`・`masked` なら 1 で終える。
  - `Ex` の性質(中 4): `ExecStartEx` の無い性質の表では 1 で終える。`+` のマークを flags に持つ ExecStartPre を描いた
    serve は通り、マークの無い同じ道の ExecStartPre なら 1 で終える。
  第 29 版で足す形(第 28 版への Codex と Claude のレビュー。同じく「読み口」の差し替えられる層の偽物で与える):
  - 読み込み済みの一覧(Codex 高 1・Claude 中 1): テンプレート `uniqnode-job@.timer` と `uniqnode-job@.service` だけが
    ファイルとしてあり、インスタンス `uniqnode-job@x.timer` は enable されず、ファイル・drop-in・symlink・状態の記録が
    無く、待っていてプロセスも無いまま読み込み済みの一覧にだけ active で載る据え物で、出力にその `timer` の行が出る。
    その service の Exec* が共有のバイナリなら 1、/usr/bin/curl だけなら 0 で終える。
  - drop-in の名: /etc/systemd/system の `uniqnode-serve@graph_c.service.d/10-local.conf` だけの形と、
    `/run/systemd/system.control/uniqnode-serve@graph_d.service.d/50-Environment.conf` だけの形が、どちらも読み込まれて
    いなくても数えられ、描いたものと違うので 1 で終える。`*.upholds/` の下の symlink だけで結ばれたインスタンスも
    数えられる。
  - 型: /etc/systemd/system に `uniqnode-feed.socket`(と `uniqnode-feed.path`)を置いた据え物で、その名を言って 1 で
    終える。
  - alias: `uniqnode-main.service` を `uniqnode-serve@default.service` への symlink にした据え物で、両方の名を言って 1 で
    終える。alias の無い据え物で、同じ `Id` が unit のファイル・読み込み済みの一覧・`--state` の 3 つから来ても、
    出力に 1 度だけ出る。
  - 真偽(Codex 中 4): 実物の busctl の JSON(`"NeedDaemonReload":{"type":"b","data":false}` の形。2026-10-01 に vega の
    旧い名の serve で root 無しに読んだ形)を生のまま読む据え物で、`false` なら通り、`true` に書き換えると 1 で終える。
    `Type=oneshot` の数えた unit は、`RemainAfterExit` が `false` なら kind が `oneshot` の行で通り、`true` なら名を言って
    1 で終える(第 30 版で改めた。第 29 版は `true` を `daemon` としていた)。json.rs の単体の試験で `true` と `false` が
    別の値に読まれる。
  - 起こす依存の先(Codex 中 5。期待値を第 30 版で改めた): 第 29 版の「`loaded` なら 1、`masked` なら 0」は、実物の
    graph_a(`Wants=wg-quick@wg1.service` を持ち wg1 は loaded で active)の据え物で 0 を求める下の項と食い違っていた。
    第 30 版の期待値は次のとおりで、下の実物の据え物の項と揃う: `Wants=wg-quick@wg1.service` を描いた graph_a で、
    先が一覧の項目の形と全部一致すれば、active でも inactive でも 0。先が `masked`、FragmentPath が違う、
    そのバイト列の sha256 が違う、drop-in がある、Environment が違う、ExecStart・ExecStop・ExecReload の字句が 1 つでも
    違う、他の Exec* がある、Exec* の道の inode が対象のバイナリと同じ、テスト用の /etc/wireguard/wg1.conf に `PostUp`(と
    `postup` の小文字)がある、のどれかなら先の名を言って 1。同じ先を `Requires=`・`BindsTo=` で持つ graph_a は 1
    (一覧は `Wants` の辺だけに効く)。一覧に無い `Wants=helper.service` は、`loaded` でも `masked` でも 1 で、
    標準エラーに「依存の無い形で install を打ち直す」が出る。`Wants=tmp.mount` と `Requires=sysinit.target` だけなら 0。
    `OnFailure=` に `uniqnode-*` でない service を持つ unit も 1。wg1 の sha256 か ExecStart の字句が違う据え物の標準
    エラーには、wireguard-tools の更新で変わったかもしれないことと、直し方の (a) 定数の改めと (b) `--after` を外した
    install の打ち直し(読み口 7441 が wg1 より先に束縛を試みるコスト)が出る(第 31 版。Claude 低 1)。
  - 間接の依存の先(第 31 版。第 30 版への Codex のレビューの高 1): `Wants=helper.target` を描いた graph_a で、
    helper.target が `Wants=helper.service` を持ち、helper.service が共有のバイナリで別のストアを開く据え物は、
    helper.service が止まっていても動いていても 1 で、先の名 helper.target を言う(一覧に無い target は辿らずに断る)。
    `Wants=helper.mount`・`Wants=helper.slice` も 1(型では通さない)。一覧の項目でも、network-online.target に
    drop-in がある、その `Wants` に helper.service が足されている、nss-lookup.target の FragmentPath が
    /etc/systemd/system の下にある、`system-uniqnode\x2dserve.slice` が `Wants` を持つ、tmp.mount が `Requires` の辺で
    `not-found`、sysinit.target が active でない、のどれかなら 1。vega の実物の値(下の項の据え物)と一致する
    network-online.target・nss-lookup.target・-.mount・tmp.mount・slice・sysinit.target だけなら 0。
  - 版の確かめ(Claude 中 3): `--probe` が何も読まず(読み口の偽物への呼び出しが 0 回)に `legacy-rollback-preflight 1`
    を出して 0 で終える。
  - 終了コード(低 5): 3 のストアと 1 のストアが混ざる据え物で 1、全部が 1 で 4、3 と 0 だけで 3。unit の断りと 3 の
    ストアが混ざれば 1。
  - inode の対(低 4): 許しの一覧の実物と `st_ino` が同じで `st_dev` が違うファイルを走らせる unit は 1 で終え、対象の
    バイナリと `st_ino` だけが同じプロセスは対象のバイナリを走らせるものと見ない。
- 実物の形を据え物に取り込む(第 28 版。第 27 版への Claude のレビューの中 4。取る時を第 29 版で改めた): 合成した
  据え物は systemd の実物の形(Environment の上書きが位置を保つこと、接頭のマークが systemd 249 では `Ex` の性質にしか
  出ないこと、boolean が `{"type":"b","data":false}` の形で出ること)を外しうる。S1d の完了条件として、vega の graph_a の
  serve(`uniqnode-serve@graph_a.service`)、`uniqnode-graph-pull.service` と timer、旧い名の serve
  (`uniqnode-serve.service`)、起こす依存の先の `wg-quick@wg1.service`(第 30 版で足した。2026-10-01 に hikalium として
  `GetAll` が読めることを確かめた)、標準の基盤の依存の先の一覧の各項目(第 31 版で足した。`Unit` の性質だけでよい)の
  性質を、読むだけの照会で JSON に取り、据え物として node/tests の下に置く。取り方は、
  vega の hikalium の端末で(root は要らない。2026-10-01 に hikalium として旧い名の serve の `GetAll` が読めることを
  確かめた) `/usr/bin/busctl --json=short call org.freedesktop.systemd1 /org/freedesktop/systemd1
  org.freedesktop.systemd1.Manager GetUnit s <unit>` で unit の道を得て、`/usr/bin/busctl --json=short call
  org.freedesktop.systemd1 <道> org.freedesktop.DBus.Properties GetAll s org.freedesktop.systemd1.Unit` と
  `... GetAll s org.freedesktop.systemd1.Service`(timer は `... GetAll s org.freedesktop.systemd1.Timer`)を打ち、出力を
  ファイルへ残す。旧い名の serve は、`@default` への移行の前に取る(第 29 版。第 28 版への Claude のレビューの中 5。
  第 28 版は移行の後に退避を一時のインストール先で読ませて取るとしたが、それには root と daemon-reload が要る。今は vega の
  旧い名の serve が動いていて root 無しに読める)。この取り込みは移行の前提に入れる(「段取り」の「本番への反映の
  前提」)。検めはこの据え物で 0(graph_a と graph-pull。graph_a の `Wants=wg-quick@wg1.service` は、wg1 の実物の
  据え物が一覧の項目と一致するので通る)と、退避との比べ(旧い名)を通る。ここまでが S1d を main に入れる条件である。
  加えて、本番への 1 回の反映の直後に、操作者に `--stage running`(読むだけ)を打ってもらう。これは S1d を main に
  入れる条件でなく、反映の後の受け入れの確かめである(第 31 版。第 30 版への Claude のレビューの中 1: 第 30 版は
  S1d のゲートに「S1d 以後のビルドを vega にデプロイして 0」を求めたが、vega への install は本番への反映そのもので、反映は
  S1d を待つので、輪になっていた)。受け入れが 1 なら、直すまで検め付きの戻す道は無い。その間は、戻すなら
  「操作者への問い」の案 3 の手順を使うか、戻さない。直しは S1d の差分(コードと据え物)で行い、ゲートを通して
  main に入れ、install で再インストールしてから受け入れを打ち直す。vega の確かめの条件と前提(第 30 版。第 29 版への
  Claude のレビューの中 1。第 29 版は「0 であること」とだけ書き、平常の vega では 0 になりえなかった): 前提は、(a) vega の Claude Code の
  セッションを全部閉じていること(セッションごとに共有のバイナリの `uniqnode mcp` が unit の外で走り、`--serve-url`
  の有無に依らず `--stage running` はそれを断る。2026-10-01 に hikalium の session scope の下で
  `/home/hikalium/.local/bin/uniqnode mcp … --serve-url http://127.0.0.1:7440` が走っていることを `ps` と
  /proc/<pid>/cgroup で確かめた)、(b) 共有のバイナリの CLI を手で打っていないこと、(c) `@default` への移行を
  済ませ、本番への反映の install で S1d 以後のビルドをデプロイしてあること(受け入れの確かめのための別の install はしない)。条件は、終了コード 0 で、標準出力の最後が `end <行の数>` で
  あること。前提を満たして 1 なら、その理由が vega の実物の形を検めが知らないことを示すので、上のとおり S1d の
  差分で直して再インストールし、受け入れを打ち直す(それまでは検め付きの戻す道が無い。wg1.conf の `PostUp` などの鍵による
  断りや、wireguard-tools の更新による wg1 の形の違いもここに入る。方針 5 の「起こす依存の先」)。断りの理由が
  閉じ忘れたセッションの mcp だけなら、閉じて打ち直す。条件を「閉じずに 1 で、断りが mcp の行だけ」とする案は
  採らなかった: 検めに全部の断りを並べ切る形と、行の種類を機械で読み分ける約束を足すことになり、確かめのため
  だけに検めの出力の面が広がるため。閉じるコストは「最終目標とのつながり」に書いた。/proc の全プロセスの
  exe を読むので root が要り、CLAUDE.md の作法どおり、ホスト(vega)・理由・記録の残る形の命令を添えた依頼として
  調整役のセッションへ送る。ホストは vega で、sudo を持つ利用者がどのディレクトリから打ってもよく、検め手は root
  として走る(`sudo -u root` で明示する):
  `( set -o pipefail; sudo -u root /home/hikalium/.local/bin/uniqnode legacy-rollback-preflight
  /var/backups/uniqnode-legacy-pinned --stage running --state /var/backups/uniqnode-legacy-rollback-state 2>&1 |
  /usr/bin/ts '%Y-%m-%dT%H:%M:%S%z' | /usr/bin/tee /tmp/uniqnode-preflight-running.log; echo "exit status: $?" |
  /usr/bin/tee -a /tmp/uniqnode-preflight-running.log )`(固定した退避が無ければ、その時点の退避を指す。pipefail が
  あるので、検め手が 0 以外で終われば `exit status:` の行にその値が出る)。記録の最後の行が `exit status: 0` で、その前に
  `end <行の数>` の行があることを読んで確かめる。0 でなければ、上のとおり断りの理由を直すか検めを直してから
  受け入れを打ち直す。
- 保留のストアと書けるストアに `uniqnode status`・fsck・get・refs を当てて終えた後、マークのバイト列が
  変わっていない(読むだけの走査の Drop はマークを書かない。第 17 版への Claude のレビューの中 1)。
- `Store` を main のスレッドで値として持つ書く CLI(put、取り込み)に、持続的な書き込みの途中と、書き込みの
  間の両方で SIGINT を送ると、途中の書き込みが終わってから `Clean` を書いて 130 で終わる。2 度目の SIGINT
  ではすぐ終わり、マークは `Running` のまま残る。serve に SIGTERM を送ると `Clean` を書いて 0 で終わる。開く
  途中(recover の最中で止める注入)に SIGTERM を送ると、開き終えてから `Clean` を書いて終わる(第 17 版への
  Claude のレビューの中 2・低 5・低 6)。閉じる役が書き込みの番の返りを待っている間(持続的な書き込みの途中で
  止める注入)に 2 度目の SIGTERM を送ると、受ける輪がすぐ終え(serve は 1)、マークは `Running` のまま残る(第 18 版
  への Codex のレビューの中 4)。
- 開く途中(recover の最中で止める注入)に SIGTERM を送り、その後の recover に失敗を注入すると、プロセスは 1 で
  終わり、マークは `Running` のまま残り、同じ boot_id の次の起動は保留に開く。開くときの sync の失敗の注入でも同じ
  (第 18 版への Claude のレビューの高 1)。
- 書き込みの番の数え値: `put_object` が封印と `write_manifest` を入れ子に呼ぶ間(内側の `write_manifest` の
  終わりで止める注入)に shutdown を送ると、外側の追記が終わるまで `Clean` が書かれない。書き込みの入口が
  `Invalid` で早く戻った後の shutdown は待たずに `Clean` を書く。書き込みの番を持ったまま(注入で)パニック
  させた serve に SIGTERM を送ると、待ち続けずにマークを残して 1 で終わる(第 18 版への Codex のレビューの高 1、
  Claude のレビューの中 3)。
- 閉じる要求の後の流入: 複数のスレッドから書き込み(put)を絶えず送り続けている serve に shutdown と SIGTERM を
  送ると、期限の内(例 5 秒)に `Clean` を書いて終わり、旗の後に取ろうとした外側の番は 503 で断られ、既に持って
  いる番の中の入れ子(封印の `write_manifest`)は断られない(第 19 版への Codex のレビューの中 3)。
- 開く途中のパニック: 開く道の中で(注入で)パニックさせると、`OpeningGuard` の Drop が `open_failed` を立てて
  旗を降ろし、待っていた終わり方が SIGKILL を待たずにマークを残して 1 で終わる(第 19 版への Claude のレビューの低 12)。
- 終わり方の 2 度呼び: shutdown の直後に SIGTERM を送る形と、シグナルの閉じ方の最中に Drop が走る形で、マークの
  `pwrite` が 1 回だけで、終了コードが 1 つに決まる。`write_failure` があるとき、どちらの順でも終了コードは 1
  (第 18 版への Claude のレビューの低 10)。
- 親の無い道を渡した serve が理由を言って終わり、データのディレクトリも `logs/` も作られない(第 17 版への
  Claude のレビューの中 3)。
- backup が、写し元のマークが `Io`・検めを通らない・持ち主の無い同じ boot_id の `Running` のとき、持ち主が
  `hold` か `opening` で答えるとき、答えの nonce がマークと食い違うとき、写す範囲の reflog が写し先の現在の世代より
  短いときに、理由を言って終了コード 1 で終え、写し先(`current` の指す先と、その世代のファイルのバイト列と
  一覧)が前と同じである。serve が動いている(その serve が書いた `Running`)ときと `Clean` のときは写す(第 17 版への
  Claude のレビューの中 4)。`opening` は、serve の recover の最中(注入で止める)に backup を走らせて確かめ、答えに
  境界が無いことも見る(第 19 版への Claude のレビューの高 1)。
- 持ち主が `write` で `write_failure` が NoSpace のとき、マークが同じ pid・nonce の `NoSpace`(マークの更新が成功した形)でも
  `Running`(マークの更新の失敗を注入して残した形)でも写し、別の nonce の `NoSpace` なら断る(第 19 版への Codex の
  レビューの中 4、Claude のレビューの低 5)。
- backup のマークの読みと書き手の `pwrite` を重ねる(debug の口で、読みの 1 度目にだけ裂けた中身を返させる)と、1 度の
  読み直しで検めを通り、2 度とも裂けていれば検めを通らないマークとして扱う(第 19 版への Claude のレビューの低 11)。
- serve がレコードを書き終えて sync の手前で止まる(注入)間に backup を走らせると、写しはそのレコードを含まず
  (答えの境界の手前まで)、その後に sync の失敗を注入して切り詰めさせても、写しと写し元の再生が同じ seq で
  割れない(第 18 版への Codex のレビューの高 2)。
- 持ち主の無いストアで、backup の写しの途中(注入で止める)に書く CLI が開いて閉じると、backup はマークの変化を
  見てその回を採らず、写し先は前と同じである。
- stage の検めの後・公開の前(注入で止める)に断らせると、写し先は前と同じ。公開の各段(stage の `gens/` への
  rename の後、`current` の rename の後・古い世代の削除の前、古い世代の削除の途中)で abort させても、`current` の
  指す世代を写して開くと fsck が通り、前回か今回の答えの ref から辿れるオブジェクトが全部読める。前回が
  「封印済み {1}、アクティブ 2」で、今回 1 回の間に封印が 2 本以上進んだ形(「封印済み {1,2,3}、アクティブ 4」)と、
  写し元で GC が走って新 pack ができた形の両方で試し、前回のアクティブだった pack 2 の中身が、どの停止点の後も
  読めることを見る(第 19 版への Codex のレビューの高 1、Claude のレビューの高 2)。次の回の backup が、残った
  stage と世代を片付けてから写す(第 19 版への Claude のレビューの低 7)。
- 写し先の排他: 境界の違う 2 つの backup を同じ写し先へ並べて走らせる(1 つ目を段取りの途中で止める注入)と、
  2 つ目は写し先のロックを取れずに何も触らず理由を言って 1 で終え、1 つ目の公開の後の `current` の世代が完全で
  ある。写し先をストアとして開いたプロセスがいる間も backup は断る(第 19 版への Codex のレビューの高 2、Claude の
  レビューの中 3)。
- hard link: 写し先の現在の世代の MANIFEST で封印済みで長さが同じ pack は link で入り(inode が同じ)、前回の
  アクティブの pack と長さの違う pack は写される。`link` の `EPERM` を注入すると写す形に倒れて backup が通る
  (第 19 版への Claude のレビューの低 6)。S1c より前の平らな形の写し先に初めて走らせると、世代の形へ移り、
  切り替えの後に平らな形の残骸が消える。
- ロックの socket に 1,000 本繋いで閉じる(読まない)接続を送った後も、backup の照会と install のロックの探りが
  期限の内に答えを得る。accept しない相手(注入で輪を止める)への照会は 5 秒の期限で理由を言って終わる。
  debug の口で照会する側の期待する uid を差し替えると、`SO_PEERCRED` の uid が違う相手として断り、輪の側の
  「自分の euid」を差し替えると、輪は答えを書かずに閉じる。答えの pid が `SO_PEERCRED` の pid と違う形(debug の
  口で答えの pid を偽らせる)も断る(第 18 版への Codex のレビューの中 5、Claude のレビューの低 11、第 19 版への
  Claude のレビューの低 8・低 13)。
- ロックを放すと、輪のスレッドが期限の内(例 1 秒)に終わって join が返り、同じ名をすぐ束縛し直せる(輪が
  accept で塞がっている間に放す形を含む。第 19 版への Claude のレビューの低 10)。マークの `fdatasync` の間(注入で
  遅らせる)に照会しても、答えは期限の内に返る(第 19 版への Claude のレビューの低 9)。
- shutdown の応答を受け取った時点で、マークが `Clean` で永続している(応答を書く前に `fdatasync` が済んだ
  ことを数える口で見る)。`write_failure` があれば本文が `"marker":"left"` と理由を言う(第 14 版への
  Claude のレビューの低 7)。

## 段取り

| 段 | 中身 | 大きさ |
|---|---|---|
| S1a | main に入っている。今の挙動は SPEC §5.3(永続化と書けない状態)、[docs/design/GC.md](#9b1ceac3-f3cf-4595-87cb-6e40ce0900e5) の D、[docs/design/LOGGING.md](#14a4e260-70af-4c52-9f19-1c116bddd004)、[docs/design/TESTING.md](#267326f7-e919-48f2-9737-fe0c0daec9d5) の「書き込みの失敗」の層(注入の字句と debug ビルドだけの口) | M |
| S1b | `open-marker`(固定長・CRC・boot_id・nonce)と開く道の 2 分岐、読むだけの走査の関数と「命令ごとの開き方」の表のとおりの付け替え、保留の serve の複製の口の 503、`uniqnode release-hold <dir>` と `uniqnode hold-status <dir>` の CLI(`Store::open` を通らない)と、SYSTEMD.md の字句を CLI の名と照らす repo_hygiene の試験、無事な終わり方の関数と 1 つの終わり方への寄せ、`CloseHandle`(閉じる手綱。書き込みの番の数え値と RAII、閉じる要求で外側の番を閉める、`OpeningGuard`、`open_failed`・`poisoned`、終わり方の 2 度呼びと `finish` の `Once`)、Store の Drop(`wrote_running` のときだけ)、SIGTERM と SIGINT の受け取り(`extern "C"`。受ける輪と閉じる役の分離)と終了コード、serve の束縛と A1・A2 の起動時の断りを開くより前へ、unit の ExecStop(system と user の `uniqnode-serve@.service`)と、操作者が採るなら system の unit の `OOMScoreAdjust=-500`(「最終目標とのつながり」のコストの案)、backup の `not_copied` の `open-marker`、テスト | L |
| S1c | ロックの socket の accept の輪(`poll` と起こし用の対、`SO_PEERCRED` の uid の絞り)と答えの写しの `Mutex`、`opening` と開き終えた後の永続化済みの境界、backup の照会(期限、uid と pid の検め)と境界までの写し、写し先より短い reflog の断り、写し先のロック、世代のディレクトリと `current` の切り替え・hard link の条件・片付け、マークの読み直し、テスト | M |
| S1d | 戻す前の検め `uniqnode legacy-rollback-preflight <固定した退避> --stage running|stopped --state <状態のディレクトリ>`(方針 5。読み口の差し替えられる層と busctl・tar の子プロセス、node/src/json.rs の `Json::Bool(bool)` への拡げと呼び手の直し、読み込み済みの一覧を含む読み込みに依らない unit の数え、service と timer でない型と alias の断り、起こす依存の先の「標準の基盤の依存の先」の名の一覧(第 31 版。型では通さない)と「安全と確かめた依存の先」の一覧(今は wg-quick@wg1.service)と他の断り、`Type=oneshot` で `RemainAfterExit=yes` の断り、install の読み戻しと `normalize`、許しの一覧、/proc の検め、保留の検め、`--probe`、試験の据え物と vega の実物の据え物)、docs/mop/SYSTEMD.md の戻す命令をその出力の形に合わせて確定すること、repo_hygiene の照らしに `legacy-rollback-preflight` の形(`--probe` を含む)を足すこと。反映の直後の vega での `--stage running` の受け入れの確かめは S1d の中身でなく、本番への反映の後に打つ(第 31 版) | L |

段ごとのゲート(第 19 版への Claude のレビューの中 4。第 19 版は S1 を 1 段の M としていたが、中身は L〜XL だった): 各段は、上の完了条件のうち自分の中身に当たる項目の試験と `cargo test` の全体が緑で、その段の差分へのレビューで高の指摘が無いと確かめてから main に入れる。S1a はゲートを通って main に入っている。S1a の中身のうちマークを要る項目(「kind が Io の状態で serve だけを起こし直す」「`crash-before-dirsync` の後に同じ boot_id で開く」「開き直したときの `writes_disabled` は、読み直したマークで分かれる」など)は S1b のゲートに入る。S1b のゲートはマーク・保留・複製の口・終わり方・シグナル・書き込みの番・閉じる要求・開く途中・2 度呼び・shutdown の応答・GC の D の競合・読むだけの走査の項目。S1c のゲートは backup の項目(写し元の検め、境界、NoSpace のマーク、マークの読み直し、公開の各段の停止点、写し先の排他、hard link、ロックの socket の照会と輪の止め方)である。S1d のゲート(main に入れる条件)は戻す前の検めの項目(据え物の各形、第 28 版と第 31 版で足した形、vega の実物の JSON の据え物)の試験と `cargo test` の全体が緑で、差分へのレビューに高が無いことである。S1d の受け入れは別に置く: 本番への 1 回の反映の直後に vega で `--stage running` が 0 を返したことの記録(前提は完了条件の「実物の形を据え物に取り込む」の項。vega の Claude Code のセッションを閉じて打つ)である(第 31 版。第 30 版への Claude のレビューの中 1。第 30 版はこの記録をゲートに入れていたが、vega に S1d 以後のビルドをデプロイすることは本番への反映そのもので、反映はゲートを待つので輪になっていた)。受け入れが 1 を返したら、直すまで検め付きの戻す道は無く、その間に戻すなら「操作者への問い」の案 3 の手順を使うか、戻さない。S1a だけの間は、書けない状態がプロセスの中でしか続かない(serve の再起動で書き込みが戻る。欠陥 9 の形は S1b まで残る)ので、本番への反映は S1a〜S1c と S1d が揃ってから 1 回で行う。

S1d を分けた決め(第 28 版。第 27 版への Claude のレビューの中 3): 第 27 版は戻す前の検めを S1b に入れ、S1b を L のままにしていた。だが検めは、busctl と tar を子プロセスで読む層、読み込みに依らない unit の数え、install の読み戻し、/proc の検め、据え物の組と、それだけで L の大きさがあり、S1b の他の中身(マーク・終わり方・シグナル)とはレビューの主題も別である。S1b に入れたまま XL と書き直す案と比べ、分ける方を採った。理由: S1b の差分をマークと終わり方のレビューに絞れ、検めの差分は systemd の実物の形に詳しいレビューに当てられる。戻す道が要るのは S1b 以後を本番にデプロイした後だけなので、本番への反映の前に S1d が入っていれば足りる(本番にデプロイされる S1b 以後のバイナリは全部この命令を持つ)。コストは、S1b と S1d の間の開発のビルドがこの命令を持たないことで、それらは検め手の候補として 2 を返し、命令は採らない。そのため、S1b 以後で S1d より前のビルドは、vega のどのインスタンスにも install しない(第 29 版の低 1。vega の install はインスタンスに依らず共有のバイナリ /home/hikalium/.local/bin/uniqnode を差し替えるので、1 つのインスタンスへの install が全インスタンスを戻す命令の無い版にする)。第 28 版はここに「S1(S1a〜S1c の総称)と FEED の F2 の前提は変えない」と書いたが、これは誤解を招いた(第 28 版への Claude のレビューの中 4): F2 の前提の中身(S1 の全体)は変わらないが、本番への反映が S1d を待つので、S1 の本番も F2 もその分だけ遅れる。遅れの量は S1d の日数そのものではない(第 30 版。第 29 版への Claude のレビューの中 2): S1d は S1b の後に始まるが、S1c とその裁定、API_AUTH の A4 と並べて進められるので、遅れるのは S1d が S1a〜S1c・S1c の裁定・API_AUTH の A4 のうち最後に揃うものより後に終わる分だけである。ありそうな形(第 31 版。第 30 版への Claude のレビューの低 2): S1d(L)も S1c(M。裁定が C なら無くなり、B なら小さく縮む)も S1b の後に始まるので、S1d がいちばん最後に終わる見込みが高く、遅れはおよそ L と M の差、裁定が C なら L の全部である(B ならその間)。案 1 では、反映の直後の受け入れの確かめ(vega のセッションを閉じて打つ数分と、1 を返せば直して再インストールするまで)もこれに加わる。S1d を反映のゲートから外す案は「操作者への問い」に置いた。

第 30 版の後の進め方(第 29 版の「この版で改訂を止め、S1d の実装に移る」を改めた。第 29 版への Claude のレビューの中 2): 次に実装するのは S1b である。S1d の `--stage stopped` は S1b の `open-marker` と hold-status の判定の上に作るが、どちらも S1b の中身で node/src にはまだ無い(2026-10-01 に node/src を grep で確かめた)ので、S1d を先に実装することはできない。S1d は S1b の後に入り、案 1 では本番への反映のゲートの前に、案 2・案 3 ではゲートの外で入る(「操作者への問い」)。文書の改訂はこの第 30 版で止める。第 21〜30 版のレビューは、毎回シェルの命令と検めの仕様に新しい端の形を見つけてきた。これ以上を文書の上で詰めるより、据え物の試験と vega の実物の JSON で確かめる方が速く確かである。残る端の形は、S1d の差分とその据え物の試験で閉じる。docs/mop/SYSTEMD.md の戻す命令のシェルは、S1d の実装と一緒に、試験の通った出力の形に合わせて確定する(それまでは手順の仕様で、打たない)。S1a・S1b・S1d の差分へのレビューで見つかるものは、文書でなくコードと据え物で直し、文書はその差分に合わせて改める。

第 31 版の記録(第 30 版への Codex と Claude のレビュー): 第 30 版の「この版で改訂を止める」を 1 度破った。理由は 2 つに限る: 操作者へ出す文の正しさ(「操作者への問い」の案 3 の進める条件と 5 の手順の漏れ、遅れの量、S1d のゲートの輪、wg1.conf の確かめと unattended-upgrades の限界。どれも操作者が裁定や依頼に答えるときに読む字句である)と、S1d の範囲の高 1 つ(型だけで通していた起こす依存の先。仕様の穴なので、仕様の字句を直してから S1d を実装する)。小さな settle の期限の直し(Codex 低 3)も同じ回に入れた。これからは、S1d の範囲の指摘は文書でなく S1d の差分(コードと据え物の試験)で直す。文書を改めるのは、操作者へ出す文が誤っているときと、その差分に文書を合わせるときだけである。

S1d を始める前の操作者への依頼(第 31 版。第 30 版への Claude のレビューの低 1。まだ送っていない。S1d に取りかかる前に、CLAUDE.md の作法どおり 1 件の独立した項目として調整役のセッションへ送る): ホストは vega。理由: 方針 5 の「起こす依存の先」の wg-quick@wg1.service の項目は、/etc/wireguard/wg1.conf に `PreUp`・`PostUp`・`PreDown`・`PostDown` の鍵が無いことを前提にする(wg-quick はそれらを bash で走らせる)。/etc/wireguard は root でないと読めず、まだ確かめていない。鍵があれば、項目の形では vega の wg1 が断られ、検め付きの戻す道が vega で使えないので、S1d の設計を始める前に扱いを決める必要がある。命令は読むだけで、鍵の名だけを出し(値や鍵の他の行は出さない)、sudo を持つ利用者がどのディレクトリから打っても同じに動く:
`( set -o pipefail; sudo -u root /usr/bin/grep -ioE '^[[:space:]]*(PreUp|PostUp|PreDown|PostDown)[[:space:]]*=' /etc/wireguard/wg1.conf 2>&1 | /usr/bin/ts '%Y-%m-%dT%H:%M:%S%z' | /usr/bin/tee /tmp/uniqnode-wg1-hooks.log; echo "exit status: $?" | /usr/bin/tee -a /tmp/uniqnode-wg1-hooks.log )`。
記録 /tmp/uniqnode-wg1-hooks.log の最後が `exit status: 1` で他の行が無ければ鍵は無い(grep の一致なし)。`exit status: 0` なら、出た行が鍵の名である。2 以上は読めなかった(理由はその上の行)。操作者は項目に「done」と書き、記録は vega のセッションが自分で読む。

S1 で一緒に直す文書(第 14 版への Claude のレビューの低 3): 配る unit のコメント「書き込み途中で
裂かれていても fsck なしで回復する(node/tests/crash.rs)」(docs/mop/systemd/system/uniqnode-serve@.service
の 37 行付近と user の 42 行付近。同じ boot_id の SIGKILL の後は保留で起きる、へ)、docs/mop/SYSTEMD.md
(116 行付近の同じ根拠、「停止」の「SIGTERM を受け取る手続きを持たないので即座に落ちる」、「更新」の
restart の説明、保留と release-hold の案内、「更新」に S1b 以後のストアへ S1b より前の checkout から install しない
注意。第 21 版への Codex と Claude のレビューの Claude 低)、backup の `not_copied`(backup.rs の 285 行付近。
`open-marker` は写さない既知の名として扱い、毎回「知らない名前」に出さない)、backup.rs の冒頭の
コメントと docs/mop/BACKUP.md の「残骸の削除は MANIFEST を置く前」「ロックを取らない」(backup の写し元の検めの
(1)〜(3) の順と、持ち主への照会へ。第 18 版への Codex と Claude のレビュー)、docs/mop/BACKUP.md の写し先の形と
戻し方(`current` の指す世代を写して戻す。第 19 版への Codex と Claude のレビュー)、docs/mop/SYSTEMD.md の「構成」の
表の backup の行(30 行付近の「取らない(写し先のロックだけを検証の間)」を、写し元のロックは取らずに持ち主へ
照会し、写し先のロックは backup の全体で持つ、へ。第 19 版への Claude のレビューの低 14)と、その下の「ロックを
取らないので serve が走っていても止まっていても同じ写しが取れる」。S1a・S1b・S1c のどの段の文書かは、各々の
中身に従う(unit と SYSTEMD.md の停止・更新・保留の案内は S1b、backup の文書は S1c)。

S1(S1a〜S1c の総称)は、段ごとに上のゲートを通してから入る。FEED の F2 は S1 の全体を前提にする。

S1b〜S1d が足す失敗の注入は、S1a の字句と数え方([docs/design/TESTING.md](#267326f7-e919-48f2-9737-fe0c0daec9d5) の「書き込みの失敗」の層)に従い、debug ビルドにだけ置く。

本番への反映の前提(第 14 版への Claude のレビューの中 5): vega の主のストアの serve は、今も旧い名の
unit `uniqnode-serve.service`(と `uniqnode-viewer.service`・`uniqnode-backup.timer`)で動いている
(2026-10-01 に `systemctl cat` と /etc/systemd/system/ の一覧で確かめた。graph_a・graph_b は既に
`@` の名)。ExecStop は `@` のテンプレートにだけ入り、install は旧い名がインストール先に残っていると何も置かずに
断る(install.rs の 43〜50 行付近の LEGACY_UNITS)ので、更新の手順(install の打ち直し)が通らない。
バイナリだけを差し替えると、ExecStop の無い unit で動き、SIGTERM の受け取りに漏れがあれば restart の
たびに `Running` が残って保留で起きる。S1 を本番へ入れる前に、docs/mop/SYSTEMD.md の「旧い名の unit
から移る」で `uniqnode-serve@default` ほかへ移す。操作者への sudo の依頼として、実行するホスト(vega)と
貼れる命令を添えて渡す。移す前に、旧い名の serve(`uniqnode-serve.service`)の実物の busctl の JSON を、完了条件の
「実物の形を据え物に取り込む」の取り方で取ってファイルに残す(第 29 版。第 28 版への Claude のレビューの中 5)。
今は旧い名の serve が動いていて、vega の hikalium の端末から root 無しに読める。移した後は旧い名の unit が無く、
読ませるには root と daemon-reload が要る。これは vega の作業のセッションが自分で打てる(sudo の依頼は要らない)。

vega のバイナリの共有(第 17 版への Claude のレビューの中 5): 旧い名の `uniqnode-serve.service` と、
graph_a・graph_b の `uniqnode-serve@graph_*.service` は、同じ /home/hikalium/.local/bin/uniqnode を走らせる
(2026-10-01 に /etc/systemd/system/ の drop-in の ExecStart= で確かめた)。共有のバイナリを差し替えると、
旧い serve の次の起動(restart・再起動)が S1 のバイナリを ExecStop の無い unit で走らせる(API_AUTH の A2 の
バイナリなら AF_NETLINK が無く主の口が全部 403)。そのため install はインストール先に旧い名の unit が残っている間は、
インスタンスに依らず何も置かずに断り、共有のバイナリも差し替えない(理由と
[docs/mop/SYSTEMD.md](#7de68e4a-e6a6-4930-8cc7-a56f90f522e2) の「旧い名の unit から移る」を言う。挙動の説明は同じ
文書の「テンプレートになる前の名の unit から移る」)。vega では、どのインスタンスの install も `@default` への
移行の後に打つ。

S1b より前のバイナリへ戻す(第 20 版への Codex と Claude のレビューの Codex 高 1): S1b より前のバイナリの
`Store::open` は `open-marker` を見ずに recover して書く。保留のストア(同じ boot_id の `Running` と `Io`、検めを
通らないマーク)をそれで開くと保留を素通りし、page cache にだけ在る完全なレコードを採ってその後ろへ書く道が戻る。
規則: S1b 以後から S1b より前のバイナリへ戻すときは、そのバイナリを走らせる全部の書き手を止めた後・バイナリを
差し替える前に、S1b 以後のバイナリ(差し替えの後にも残るよう、退避の外に置いた検め手)で、止めたものが使う
全部のストアに `uniqnode hold-status <dir>` を打ち、全部が 0 のときだけ戻したバイナリで起こす(第 21 版への
Codex と Claude のレビューの Codex 高 1・Claude 中)。「全部の書き手」は一覧で数えず、プロセスで確かめる
(第 22 版への Codex と Claude のレビュー。第 22 版までは命令が知る unit とストアの一覧に寄せていて、一覧に無い
ストアを開く mcp の Local や手で打った CLI(Codex 高 2)、前の回に戻して起きている旧い serve(Codex 中 5)を
漏らした): 命令が知る unit(vega では `uniqnode-*` の serve・viewer・backup・graph-pull の全部。旧い名と `@` の
全インスタンス)を止めた後に、/proc の全プロセスの実行ファイルを解き、共有のバイナリ・退避のバイナリ・検め手の
どれかを走らせるものが残っていれば、pid と cmdline を言って差し替えずに止まる。実行ファイルは道と inode の両方で
比べ、解けないプロセスは、消えた・ゾンビ・カーネルのスレッドと確かめたときだけ除き、他は断る(第 23 版への Codex と
Claude のレビューの Codex 高 1。読めない生きたプロセスを該当なしと扱うと、別のストアを開く Local を漏らしうる)。
同じ門を何かを止める前にも通し(unit の cgroup の中のものを除く)、そこで断れば何も止めない(同じレビューの Claude 中 2)。
除いた unit の中で何が走るかは unit の形で縛る。第 26 版はこれをシェルの門(Exec* の道の許しの一覧と、
`Environment` の `UNIQNODE_DATA_DIR`)で書いたが、第 26 版への Codex のレビューは、`EnvironmentFile=` の上書き、
`WorkingDirectory=` に対して解かれる相対の道、`RootDirectory=`・`RootImage=`・bind mount のように、unit が検めた
ものと別のストアを開く設定を新たに 3 つ挙げた(高 1・高 2)。第 21 版から、門のレビューのたびに同じ種類の漏れが
見つかっている。シェルでは systemd の設定を漏れなく数え上げられないので、第 27 版で、unit・ストア・プロセス・
保留の検めを S1b 以後のバイナリの `uniqnode legacy-rollback-preflight`(方針 5 の「戻す前の検め」)へ移した。
戻す道は S1b を入れた後にしか要らないので、検め手は定義から S1b 以後のバイナリで、判断は手で辿る代わりに
cargo の試験の据え物で固定する(完了条件)。第 28 版で実装を S1d に分けたので、検め手は S1d 以後のビルドに限り、
S1b 以後で S1d より前のビルドは vega のどのインスタンスにもデプロイしない(第 29 版の低 1。「段取り」)。検めは、install の描く unit を install.rs と性質ごとに比べて一致する
ものだけを通し(描いたものに無い設定は 1 つでもあれば断る)、install が描かない unit は Exec* の道が realpath と
inode で短い許しの一覧(vega では /usr/bin/curl だけ)に一致するときだけ通す(第 28 版。第 27 版の「対象の
バイナリを走らせないときだけ」は拒みの一覧で、包みのスクリプトや env・symlink を漏らした)。unit は読み込みの
状態に依らずに数え、命令の状態に記録された unit も数えに入れる(第 28 版。第 27 版は読み込み済みの unit だけを
数え、止めて disable した `@default` などのストアを漏らした。第 29 版で読み込み済みの一覧を和に戻し、drop-in は
全部の `*.conf` から名を取り、service と timer でない型と alias を断る)。ストアは通った unit の描かれた値からだけ取る。
実装は S1d に分け、本番への反映の前に入れる(「段取り」)。
第 25 版までの、unit の中のプロセスの argv からストアを拾って残す形はやめたまま(拾い損ねると検めずに起こす
道が残った)である。docs/mop/SYSTEMD.md の命令は、固定した退避の検め・状態の読み込み・検め・状態の和の書き込み・
止める・止めた後の検め・差し替えと展開・展開した後の検め・起こすの 1 本に縮み、各検めの後に起こす記録のある unit が
検めの出力に全部あることを確かめる。S1d がこの検めを実装するまでは手順の仕様として置く(S1d の実装と一緒に確定する)。打ち直しでも止めたものを起こし落とさないよう、
起こし直す unit は退避の隣の状態のディレクトリに和で残し、全部が 10 秒続けて active と確かめてから完了とする。この命令は
まれな非常の道なので、普通でないものは扱わずにわざと断り、断りは操作者が手で直して打ち直す。やめるときは、
どの段で止まっても同じ 1 つの手順を 2・1・3 の順にとる(第 29 版。第 28 版への Claude のレビューの中 3): 2. 旧い名の
unit を展開した後なら、それを外して、S1d 以後で検め手と同じコミットの checkout から install を打ち直す(install は
共有のバイナリも替える)。1. 共有のバイナリがまだ退避と同じなら、確かめた S1d 以後の検め手をデプロイする。3. 止めたものを
restart で起こし直し(旧いバイナリで起きているものも替える)、enable と restart が成功し、1 つずつ 10 秒続けて
active で(serve は /v1/status も答え)、enable し直した `@default` が enabled と確かめてから状態と検め手を消す(第 28 版。
第 27 版への Codex のレビューの中 2・低 5。手順は打つたびに状態を読み直す)。3 は起こす前に、固定した退避を解けて
共有のバイナリが退避と違う(`cmp` の一致・不一致・比べられないを分け、比べられなければ断る)こと、共有のバイナリが
`--probe` で S1d 以後と確かめた版で、検め手のファイルがあればそれとも同じであること(第 30 版。第 29 版への Codex の
レビューの中 3。検め手のファイルがあっても `--probe` を省かない)、旧い名の unit が
/etc/systemd/system に無く(4 つの unit のファイルに加えて、退避の tar が持ちうるそれぞれの `.d` のディレクトリも見る。
第 30 版。第 29 版への Claude のレビューの低 3)止まっていることを確かめ、どれかが言えなければ何も変えずに止まる(第 29 版。第 28 版への
Codex のレビューの中 2・Claude のレビューの中 3。第 28 版は退避を解けて `cmp` が一致したときだけ断り、解けない・
読めないときは旧いバイナリのまま進みえた)。状態のファイルは、不在と、在るが読める通常のファイルでない形(ディレクトリ・
symlink・壊れたリンク・読めない)を分け、後者と読みの失敗では消さずに止まる。命令の本体とやめる道は同じ読み方を
使う(第 29 版。第 28 版への Codex のレビューの中 3)。読み方は、ファイルの中身を先に全部読み、その読みの終了コードが
0 のときだけ行を検め、全部の行が通ってから返す(第 30 版。第 29 版への Codex のレビューの中 2。第 29 版の
`while read … || [ -n "$u" ]` は読みの途中の I/O の誤りを EOF と同じに扱い、途中までの一覧で状態を上書きしえた)。
読みが失敗すれば、配列も状態のファイルも変えずに止まる。起きたかの確かめは、serve と viewer が `Type=exec`・
`Restart=on-failure`・`RestartSec=2s` で exec の直後に active になり、落ちても 2 秒で起き直す(2026-10-01 に
`systemctl show` で確かめた)ので、1 度の active を確かめとしない。active を見てから 10 秒後にも active で、MainPID・
NRestarts・ActiveEnterTimestamp が変わっていない(その窓の始めより前に active に入り、その間に起き直していない)ことを
求め、合わせて 90 秒(install の待ちの上限 `WAIT_BOUND` と同じ)まで待つ。serve には、install と同じく
(install.rs の 1405 行付近の `status_node_id`)unit の User= として主の口の `/v1/status` を 2 秒の期限で引き、node_id が
答えに在ることも求める(第 29 版。第 28 版への Claude のレビューの中 2)。/v1/status が答えた後に MainPID・NRestarts・
ActiveEnterTimestamp をもう 1 度読み、10 秒の窓の始めと 1 つでも違えば(窓と HTTP の間に起き直した)安定の確かめから
やり直す。90 秒の期限は sleep の和でなく実の経過時間(bash の `SECONDS`)で数え、curl と `systemctl show` に掛かった
時間も入れる(第 30 版。第 29 版への Codex のレビューの中 4。第 29 版は 10 秒の一致の後に systemd を見ずに HTTP だけを
試し直し、その間の起き直しを通しえた)。期限は、10 秒の窓を始める前(残りが 10 秒に満たなければ窓を始めずに
期限切れとする)と成功を返す前の両方で確かめ、`systemctl show` は `timeout` で残りの時間に、curl の `--max-time` は
2 秒と残りの小さい方に縛る(第 31 版。第 30 版への Codex のレビューの低 3。第 30 版は成功の `return 0` が期限の
確かめより先にあり、84 秒で窓を始めれば 94 秒で成功を返しえ、`systemctl show` の待ちにも上限が無かった)。S1b 以後の
バイナリはどの状態のマークでも保留を守るので、始まったときのバイナリで起こし直す枝は持たない(第 26 版。第 25 版までは
バイナリを時刻や inode で見分けて段ごとに案内を変えていて、その枝ごとに新しい端の形が見つかった)。一回走る service は起こし直す unit に入れず、終わりを待つだけにする
(timer が次に起こす。同じレビューの Codex 中 2)。止める前に動いていた `@default` を起こし直す一覧(default-active)
からも一回走る service を外す(第 30 版。第 29 版への Claude のレビューの低 1。`uniqnode-backup@default.service` が
走っている間に検めると activating として載り、restart しても active に届かず、確かめが通らない。`other` の group と
同じ扱い)。検め手は退避の外の /var/backups/uniqnode-legacy-checker に置き、
無ければ今の共有のバイナリが退避と違うときだけ候補として写し、最初の検めが 0 で終わって出力が読める形のとき
だけ採る(第 28 版。第 27 版への Codex のレビューの中 3)。検めの命令を知らない版(終了コード 2)や走れない候補は
使わない。採ったときは sha256 と mtime を記録し、今の共有のバイナリと違えばそう言って止まる。検め手は vega で最後に打った
install と同じコミットのビルドでなければならない(第 29 版の低 2)。検め手は戻し終えたときとやめ終えたときに消す(第 27 版への Claude のレビューの低 4)。
3 なら起こさず、方針 5 の戻し方を済ませ、検めが 0 を返すようになってから戻す:
同じ boot_id の `Running` と `Io` はホストの再起動で解ける。検めを通らないマークは、ホストの再起動か、umount・fsck・
mount し直して page cache を捨てた後に release-hold するか、検め済みの backup から戻す。再起動できずに umount・fsck・
mount し直したときも、その後の release-hold で戻す。どのマークでも、page cache を捨てる前の release-hold はしない
(方針 5 の前提。第 21 版への Codex と Claude のレビューの Codex 中 4)。1(断り。ロックの持ち主がいるストアや
ストアでない道を含む)と、4(どのストアも 1)と、2(検め手が命令を知らない、引数の誤り)も 0 でないので起こさない。
旧いバイナリに検めを頼らない。既知の限界: 検めが見るのは今走っているプロセスと system の `uniqnode-*` の unit
だけで、今走っていない書き手(`uniqnode-*` でない unit、user の unit、cron)は覆わない。それらが旧いバイナリを
起こしうるなら、戻す前に操作者が止める。数えた unit の起こす依存の先(install が `--after` から描く `Wants=` の先など)は
この限界に入れない: 止めておいても親の起動で起こし直されるので、検めは、コードの定数の「安全と確かめた依存の先」の
一覧の項目(vega では wg-quick@wg1.service。共有のバイナリを走らせない形を FragmentPath・Exec* の行・inode・wg1.conf の
鍵で固定する)と一致する `Wants` の先だけを走ったまま通し、他は `masked` でも断る(第 30 版。第 29 版への Codex の
レビューの高 1・中 5・低 7、Claude のレビューの低 2。方針 5 の「戻す前の検め」の「起こす依存の先」)。第 29 版の
`systemctl mask --runtime` と unmask の手順はやめた。断られた依存の先は、その依存の無い形で install を打ち直してから
戻す。型が target・slice・mount の先も型では通さず、「標準の基盤の依存の先」の名の一覧の項目と形が一致するときだけ
辿らずに通し、他は断る(第 31 版。第 30 版への Codex のレビューの高 1。target が `Wants=` で検めていない service を
起こす道を閉じる)。その一覧のうち sysinit.target だけは自身の起こす依存の先の集合を固定しないので、
/etc/systemd/system/sysinit.target.wants/ に足された service や、パッケージの更新で変わった中身は検めない。これは
既知の限界で、起動の基盤に共有のバイナリを走らせる service を足したなら、戻す前に操作者が外す。もう 1 つの既知の
限界(第 31 版。第 30 版への Claude のレビューの低 1): vega には unattended-upgrades が入っていて(jammy-security を
自動で入れる)、wireguard-tools の更新で wg-quick@.service のバイト列か Exec* の行が変われば、wg-quick@wg1.service の
項目が一致しなくなり、戻す道が要るそのときに検めが断る。直し方は、定数を改めた S1d 以後のビルドを再デプロイするか
(コードの変更・レビュー・ビルドの時間)、`--after` を外して install を打ち直すか(読み口 7441 の束縛が wg1 より先に
走って失敗し、起き直しが起動の回数の上限に当たれば手で起こすまで読み口が答えない)で、どちらも検めの標準エラーが
言う(方針 5 の「起こす依存の先」の「更新による断り」)。
docs/mop/SYSTEMD.md の旧い名の unit へ戻す命令はこの形で書いてある。

旧いバイナリへ落ちる他の道(第 21 版への Codex と Claude のレビューの Claude 低):

- 古い checkout からの install: install は共有のバイナリを rename で置き換える(install.rs の `install_binary`)。
  S1b より前の checkout で install を打つと、止める・検める段なしに、次の起動から全インスタンスが旧いバイナリで
  走る。S1b 以後の install にこれを断らせることはできない(打つのは旧い checkout の install だから)。既知の限界とし、
  docs/mop/SYSTEMD.md の「更新」に、S1b 以後のストアへ S1b より前の checkout から install しないこと、戻すなら
  上の規則の命令(全ストアの hold-status)を先に打つことを書く(S1b の文書の直し)。
- MCP の Local の `exec` による差し替え: 実行ファイルが更新されると自分を `exec` で差し替える(mcp.rs の
  `exec_replacement`)ので、共有のバイナリが旧いものへ戻されると、走っている Local も旧いイメージへ替わる。
  S1b 以後の Local は `exec` の前に `Clean` を書いて閉じる(方針 5)ので、差し替えの瞬間に保留を作らない。ただし
  差し替えの前から保留だったストアでは、Local は保留で開いていて `exec` の後の旧いイメージがマークを見ずに書く。
  上の規則の命令は、共有のバイナリを走らせるプロセスが 1 つでも残る間は差し替えない(--serve-url の有無に依らず、
  走っている Local はその門で止まる)ので、その命令で戻すならこの形は起きない(第 22 版への Codex と Claude の
  レビューの Codex 高 2。第 22 版は全ストアを検めることで防げるとしていたが、検めるのは命令が知るストアだけで、
  別のストアを開く Local を漏らした)。この保証は門が読めないプロセスに対して閉じていることに拠る(第 23 版は
  exe を読めない生きたプロセスを該当なしと扱い、保証が成り立たなかった。第 23 版への Codex と Claude のレビューの
  Codex 高 1)。古い checkout の install で戻した形は 1 つ目の既知の限界に含まれる。
- 手でのコピー(`cp` で共有のバイナリを置き換える): 1 つ目と同じ既知の限界で、規則の命令を使う。

既知の限界(戻した後): 旧いバイナリが走る間は S1 の守りが無い(今と同じ)。旧いバイナリはマークを書かないので、その間の
書き込みの誤りをマークは知らず、後で S1b 以後へ上げ直すと、戻す前の `Clean` のまま書ける道で開く。旧いバイナリの間に
書き込みの誤りを見たら、上げ直す前にホストを再起動する。戻す命令のやめる道で S1b 以後へ上げ直すときも同じで、
旧い名の unit を起こした後(旧いバイナリが走った後)にやめるなら、その間に書き込みの誤りを見ていればやめる道の
3 の前にホストを再起動する(第 26 版への Claude のレビューの中 1)。

## 操作者への問い

裁定が出るまで、この文書は今の形(下の問いでは案 1)のまま置く。S1c の範囲の問いは「命令ごとの開き方」の後に
ある。

### S1d を本番への反映のゲートに残すか(第 29 版。第 28 版への Claude のレビューの中 4。第 30 版で案 3 と遅れの量を直し、第 31 版で案 3 の進める条件と 5 の中身、案 1 の受け入れ、遅れのありそうな形を直した。裁定待ち)

背景: 本番への反映は S1a〜S1c と S1d が揃ってから 1 回と決めている(「段取り」)。S1d(L)は、S1b を入れた後に
S1b より前のバイナリへ戻すまれな非常の道の検めで、平常の日の lamalium の保存と検索には関わらない。S1d は S1b の
マークと hold-status の上に作るので S1b の後に始まり(S1a は main に入っていて、次に実装するのは S1b。「段取り」)、S1c とその裁定、
API_AUTH の A4 と並べて進められる。それでもゲートに入っているので、S1d が S1a〜S1c・S1c の裁定・API_AUTH の A4 の
うち最後に揃うものより後に終わる分だけ、S1 の本番への反映が遅れ、S1 を前提にする FEED の F2(lamalium の文書の
毎時の取り込み。日々の仕事に直に効く)も同じだけ遅れる(第 30 版。第 29 版は S1d の日数だけ遅れると書いていた。
第 29 版への Claude のレビューの中 2)。ありそうな形(第 31 版。第 30 版への Claude のレビューの低 2): S1d(L)も
S1c(M。裁定が C なら無くなり、B なら小さく縮む)も S1b の後に始まるので、S1d がいちばん最後に終わる見込みが高く、
遅れはおよそ L と M の差、裁定が C なら L の全部である。案 1 では反映の直後の受け入れの確かめもこれに加わる。
第 21〜31 版のレビューは毎回この検めに新しい端の形を見つけてきたので、S1d に掛かる日数、したがって遅れの大きさは
読みにくい。

選択肢:

- 案 1(今のまま): S1d をゲートに残す。結果: 反映の直後の受け入れの確かめ(vega で `--stage running` が 0。「段取り」の
  S1d の受け入れ)が通れば、その時から戻す道が検め付きで使える。受け入れが 1 なら、S1d の差分で直して再インストールするまで
  検め付きの戻す道は無く、その間は案 3 の手順で戻すか、戻さない。S1d が他の前提より後に終わればその分だけ S1 と
  F2 の本番が遅れ(ありそうな形では L と M の差、S1c の裁定が C なら L の全部)、受け入れの確かめ(vega のセッションを
  閉じて打つ数分と、1 なら直すまで)もそれに加わる。
- 案 2(手順で禁じる): S1d をゲートから外し、S1d が入るまで S1b より前のバイナリへ戻すことを手順で禁じる
  (docs/mop/SYSTEMD.md の戻す命令に「S1d が入るまで打たない」と書き、S1b 以後で不具合が出たら前へ戻さずに直して
  進める)。結果: S1 と F2 は S1d を待たずに本番へ届くが、その間に戻したくなる不具合(保存が 503 のまま戻らない
  など)が出ると、直すまでその不具合のまま走る。
- 案 3(再起動を挟み、再起動の後に S1b 以後のバイナリで検めてから戻す): S1d をゲートから外し、S1d が入るまでの
  戻し方を次の短い手順にする(第 30 版で直し、第 31 版で 4 の進める条件と 5 の中身を直した形。第 30 版の形は操作者へ
  訂正として送ってあり、第 31 版の直しも訂正として送る)。1 の前に vega の Claude Code のセッションを閉じ、5 が済む
  まで開かない。
  1. uniqnode の unit を全部止めて disable する(旧い名と `@` の serve・viewer・backup の timer、graph-pull の timer)。
  2. 共有のバイナリを S1b 以後のもののまま置いてホストを再起動する(再起動の前には差し替えない)。
  3. 再起動の後、どの unit も起こす前に、その S1b 以後のバイナリの `uniqnode hold-status <dir>` で全部のストアを
     検める。vega のストアは default・graph_a・graph_b の 3 つで、一覧は手で書く(2026-10-01 に各 serve の
     `UNIQNODE_DATA_DIR` を `systemctl show` で読んだ値: /work2/llm_playground_host_dir/uniqnode-store・
     /work2/llm_playground_host_dir/uniqnode-graph-replica・/work2/llm_playground_host_dir/uniqnode-graph)。
  4. 全部のストアの hold-status が 0 のときだけ 5 へ進む。どれかが保留(終了コード 3)か誤り(1・2)なら 5 へ進まず、
     止まって操作者に問う。release-hold は自動では打たない。保留のストアは方針 5 の戻し方で解いてから 3 を打ち直す:
     検めを通らないマークなら、2 の再起動で page cache は捨ててあるので、操作者が確かめて release-hold するか、検め済みの
     backup から戻す。保留のまま旧いバイナリで進める(旧いバイナリがマークを無視して開く)ことは案 3 に含めない。それを
     許すなら、方針 5 の解除の条件の例外として、条件・危険・上げ直したときのコストを分けて書いた別の裁定が要る。
  5. docs/mop/SYSTEMD.md の戻す命令の本体と同じことを行う: (a) 共有のバイナリ /home/hikalium/.local/bin/uniqnode を
     固定した退避 /var/backups/uniqnode-legacy-pinned の uniqnode へ差し替える(隣へ `install` してから `mv`)。
     (b) 固定した退避の units.tar.gz から旧い名の unit を /etc/systemd/system へ展開する。`@default` の serve・viewer・
     backup の timer は 1 で disable したまま enable し直さず起こさない(旧い名の serve と主の口 127.0.0.1:7440 を、
     旧い名の viewer と 7450 を取り合わない)。(c) `systemctl daemon-reload`。(d) nft の表 `inet uniqnode_default` が
     あれば消す(SYSTEMD.md の本体の命令と同じ。旧い名の serve は自分の表 `inet uniqnode` を張る)。(e) 旧い名の
     serve・viewer・backup の timer を enable して起こし、graph_a・graph_b の serve と viewer、graph-pull の timer、
     graph_a・graph_b の backup の timer も enable し直して起こす(どれも旧いバイナリで走る。それらのストアは 3 で
     検めてある)。(e) を落とすと、主の口 7440・読み口 7441・viewer 7450 に加えて、graph の口 7442〜7445
     (lamalium-plan)と graph の viewer 7452・7454、毎分の graph-pull と backup が止まったままになる。起きたかは、
     SYSTEMD.md の「起こす」と同じく、1 つずつ 10 秒続けて同じプロセスで active(serve は /v1/status も)で確かめる。
  第 29 版の案 3 は差し替えてから再起動し、「保留はどのマークも再起動の後なら開いてよい形になる」としていたが、検めを
  通らないマークは再起動の後も保留が続き release-hold が要る(方針 5 の「戻し方」)ので、その根拠は誤りだった(第 29 版への
  Codex のレビューの中 6・Claude のレビューの中 3)。直した形では、同じ boot_id の `Running` と `Io` は再起動で boot_id が
  変わって 0 になり、検めを通らないマークは 3 で残るので 4 で止まる。第 30 版は 4 で止まった後に操作者が release-hold せずに
  進む道を結果の中で認めていたが、それは方針 5 の解除の条件を守らない(第 30 版への Codex のレビューの中 2)ので、
  第 31 版で全部が 0 のときだけ進む形に絞った。
  結果: S1 と F2 は S1d を待たず、戻す道も残るが、戻すたびに再起動が手で起こした llama-server(8082〜8084)も止め、
  lamalium の推論と uniqnode の埋め込み・rerank が手で起こし直すまで止まる。どれかのストアが保留なら、方針 5 の
  戻し方(release-hold か backup からの戻し)を済ませて 3 が全部 0 を返すまで戻せず、その間は 1 で止めた全部の口と
  timer が止まったままである(戻す前に保留を解くので、上げ直した後に検めを通らないマークが残って保存が 503 になる形は、
  案 3 の中では起きない。第 30 版の結果の「上げ直すと release-hold まで 503」は保留のまま進む例外のコストで、案 3 から
  外した)。「unit の数えに依らない」という利点は第 29 版より弱い: unit を数えない代わりにストアの一覧を手で書くので、
  一覧から漏れたストアは検めない(vega でストアを足したら一覧も直す)。1 と 5 の間に旧いバイナリが走らないことと、
  5 の (e) で起こす unit の一覧も手で確かめるだけで検めない。手順の作成とレビューの大きさは S のまま。

案 2 と案 3 では S1b 以後で S1d より前のビルドを本番にデプロイするので、「段取り」の「S1b 以後で S1d より前のビルドは
vega のどのインスタンスにも install しない」はそれに合わせて改める。

推す案: 案 3(理由は第 29 版と同じで、第 31 版で進める条件に合わせて直した)。S1d が守るのは滅多に使わない非常の
道で、その検めのために日々の仕事に効く F2 を遅らせうる(ありそうな形で L と M の差、裁定が C なら L の全部)のは
割に合わない。案 3 は戻す道を残したまま、そのコスト(再起動と、手で書くストアの一覧と起こす unit の一覧)を戻すとき
だけに払う。同じ boot_id の保留は再起動で解け、解けない検めを通らないマークは 3 の hold-status が見つけ、4 は全部の
ストアが 0 になるまで旧いバイナリへ進まないので、第 21〜31 版で漏れが見つかり続けた unit の数えに頼らずに、手で
書いたストアの一覧の範囲で方針 5 の解除の条件を守れる(一覧から漏れたストアは守れない)。保留のまま進めたくなる
場合は案 3 の外で、別の裁定になる。S1d はゲートの外で実装を続け、入って受け入れの確かめが 0 を返したら案 3 の手順と
置き換える。案 2 は手順が最も小さいが、S1b 以後の不具合で保存が止まったときに逃げ道が無い。
