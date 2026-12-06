# VEGA-LLM — vega の 3 つの llama-server を利用者 lamalium の systemd の user 単位の unit で動かす

<a id="71cc086a-cf00-4bb8-bddb-ef5aa68562fe"></a>

読み手は、vega の LLM のサーバーを更新し、再起動し、止める担当 (vega の Claude のセッションなど)。
unit は lamalium の `lamalium host vega-llm-user-unit` が書く。設計とその検証の内容は lamalium の
docs/plan/VEGA-LLM-USER-UNIT.md (uuid 743c8fe7-c750-4bb6-b2a3-dd2d3717bf91) にある。uniqnode のバイナリには
埋め込まない (node/src/install.rs の unit とは別)。

## 何のためか

vega は次の 3 つの llama-server を動かす。どれも sudo の群にも ssh の秘密鍵にも届かない利用者 lamalium の
プロセスで、バイナリは /work2/llm/vulkan/llama-b10025/llama-server である。

| unit | ポート | モデル | 使う側 |
|---|---|---|---|
| llama-server-gpt-oss-120b.service | 0.0.0.0:8082 | gpt-oss-120b (MXFP4、3 分割で 63.4 GB) | lamalium の helpdesk、review、qa_translate (crystal の 10.10.128.2 から) |
| llama-server-bge-m3.service | 127.0.0.1:8083 | bge-m3 (FP16) | uniqnode serve の `--embed` |
| llama-server-bge-reranker-v2-m3.service | 127.0.0.1:8084 | bge-reranker-v2-m3 (FP16) | uniqnode serve の `--rerank` |

2026-10-25 までは 3 つとも端末から手で起動していたので、vega を再起動すると戻らなかった。その間、lamalium の
review と qa_translate は vega に届かず、uniqnode の検索は埋め込みと rerank を使えずに BM25 だけと元の順位に
落ちていた (node/src/embed.rs と node/src/rerank.rs の冒頭)。10-25 から利用者 hikalium の user 単位の unit で
動かし、2026-12 に、GPU のサーバーを利用者 lamalium の user unit で動かす操作者の裁定 (2026-11-26、lamalium の
rulings/Rulings/GpuServersRunAsLamaliumUserUnits.lean) に従って lamalium へ移した。

## 決めたこと

- 8082 は全アドレス (0.0.0.0) で待ち受け、nft の規則も CORS の設定も変えない。2026-10-25 の測定 (送信元の
  IP アドレスは特定できず、設定から分かる呼び手は crystal だけ) を材料に、操作者が選択肢 C を選んだ
  (2026-10-25T15:53Z)。
- lamalium は linger が有効なので、user 単位の unit も vega の起動で起動する。
- gpt-oss と bge-m3 の引数は、/work2/llm の起動のスクリプト (run-gptoss120b.sh と run-bge-m3.sh) が決める。
  unit はスクリプトを呼ぶだけなので、引数を変えるときはスクリプトを直して unit を再起動する。gpt-oss は環境変数
  HOST=0.0.0.0 だけを与える (スクリプトの既定は 127.0.0.1)。reranker には起動のスクリプトが無いので、引数を
  unit に書く。値は 2026-08-18 から手で起動していた版と同じである
  ([docs/analysis/20261001-vega-gpu-vram.md](#f24219ab-96b3-47af-9ea7-ef1ebb80fc47))。
- 起動の順序は付けない。VRAM (RTX 2080、8 GiB) は 3 つの合計で約 4.1 GiB で、どの順でも収まる。
- `Restart=always`、`RestartSec=30`、`StartLimitIntervalSec=0` で、落ちたら 30 秒ごとに回数の上限なく起動し直す。
  /work2 は fstab で nofail が付いており、user 単位の unit は system の mount の後に順序を付けられない。mount の
  前は WorkingDirectory が無くて起動が失敗し、mount の後の試みで起動する。
- 出力は journal に入る。

## 更新と停止

vega で、sudo を持つ利用者が実行する。`<uid>` は `id -u lamalium` の値である。

- 再起動: `sudo -u lamalium XDG_RUNTIME_DIR=/run/user/<uid> systemctl --user restart <unit>`。起動のスクリプトの
  引数だけを変えたときも、これだけでよい。
- 状態: 同じ前置きで `systemctl --user status <unit>`。
- 止める: 同じ前置きで `systemctl --user stop <unit>`、自動の起動もやめるなら `systemctl --user disable <unit>`。
- ログ: `sudo journalctl _UID=<uid> _SYSTEMD_USER_UNIT=<unit>`。
- unit の中身を変えるときは、lamalium の container/src/hostvegallm.rs を直して main へ入れ、vega で
  `lamalium host vega-llm-user-unit` を実行し直す (中身が変わった unit だけを restart する)。
- 検証の仕方: 3 つの `curl -s http://127.0.0.1:<ポート>/health` が 200 を返し (gpt-oss は読み込みの間 503 を返し、
  約 40 秒で 200 になる)、`nvidia-smi --query-compute-apps=pid,used_memory --format=csv` に 3 つの unit の
  llama-server の pid が出る (Vulkan の機器が見えないと、llama-server は CPU で動いて 200 を返す)。
- hikalium の user unit へ戻すときは、vega で `sudo lamalium host vega-llm-user-unit --rollback` を実行する。
  hikalium の 3 つの unit のファイルが残っている間だけ使える。
