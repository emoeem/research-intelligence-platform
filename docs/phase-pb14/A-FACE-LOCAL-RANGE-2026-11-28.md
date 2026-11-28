# §十四 a 面：本地靶场实战校验报告（2026-11-28）

## 结论

**PASS。** 平台 Web 研究工具链对一次性本地 DVWA 靶标（podman 回环，用完即删）
真实可用：HTTP 检查、目录发现、指纹、payload 助手四项全过；宿主优先执行面
（零容器派发）按宿主软件包纪律跑通；知识检索联动（RTIS KB）命中 2 条 DVWA
模板并取到全文用法。

## 靶标

| 项 | 值 |
|---|---|
| 镜像 | docker.io/vulnerables/web-dvwa:latest（digest ab0d83586b6e…） |
| 端点 | http://127.0.0.1:8081（仅回环） |
| 生命周期 | 本次校验结束即 `podman rm -f pb14-dvwa` |

## 执行链（宿主优先，零容器派发）

1. **工具本体宿主直跑**：`containerfiles/rip-tool-webresearch/http_inspector.py`
   （rip.http.inspect 的工具本体，D-TC-03 帧协议同款）经
   `RIP_TASK_OUT=/tmp/pb14-out` 宿主执行（本批新增 env 覆盖，容器缺省
   /task/out 不变）；等效输入契约 {"url","method","save_body"}。
2. **HTTP 检查**：
   - GET /login.php → 200，1523B，text/html
   - GET / → 200（redirects=1 → /login.php，重定向链追踪正确）
   - HEAD 面：GET /robots.txt → 200，26B，text/plain
3. **指纹**：三响应一致 `Server: Apache/2.4.25 (Debian)`（DVWA 镜像真实指纹）。
4. **目录发现**（9 路径 sweep，同工具本体逐路径）：
   - 暴露面命中：`setup.php` 200（4075B，DVWA 初始化页）、`/config/` 200
     （目录列表形态）、`CHANGELOG.md` 200（7296B 版本披露）、`docs` 200、
     `security.php`/`instructions.php`/`phpinfo.php` 可达、`.htaccess` 403
   - 404 对照：`config.inc.php`
5. **payload 助手（知识联动）**：RTIS KB `redteam_poc_search("DVWA")` 命中 2 条
   （nuclei-dvwa-default-login critical / nuclei-dvwa-headless-automatic-login
   high），取全文：模板本地在位
   `/usr/share/nuclei-templates/http/default-logins/dvwa/dvwa-default-login.yaml`，
   用法 `nuclei -t <模板> -u TARGET`。该 POC 为 POST 型默认口令检测，属 T2 面
   （T1 工具本体按设计拒绝 POST；T2 执行走 authorization_ref 闸，见
   TOOL-CONTRACT §9.1）。

## 过程修复（如实记录）

1. 容器派发链尝试实录：`rp-tool run` 经 MCP 通道两连败
   （①相对 workspaces_root 进 podman 卷名非法 →
   `RP_WORKSPACES_ROOT` env 覆盖补齐（rp-mcp，与 RP_DOC_INPUT_ROOT 同口径）；
   ②structured result 输出校验 null vs string）→ 按宿主软件包纪律改宿主直跑
   工具本体，容器派发链留作后续 T2 面修（缺陷记录在案）。
2. `http_inspector.py` 加 `RIP_TASK_OUT` 输出根覆盖（容器行为零变化）。
3. rip-tool-webresearch 镜像重建（此前清理），digest 三处台账同步
   （manifest json/yaml + README），新 digest
   sha256:247bf7b9695dd08d26a4101aa161d2e4f410f5dcf685bd4b387433fb6a487f9d，
   V-9 守卫 podman_host_egress 5/5 复绿。

## 红线

- 靶标为本机一次性容器（回环），无第三方资产涉入；全部请求 GET 只读。
- 生产 `migrations/platform*.db`、RTIS `knowledge.db` 零写；演练 DB 为一次性
  副本（/tmp/pb006-live.db）。
- 容器/临时目录用完即删（pb14-dvwa 校验后清理）。

## 复现

```bash
cd /media/emo/code/pensting/research-platform
podman run -d --name pb14-dvwa -p 127.0.0.1:8081:80 docker.io/vulnerables/web-dvwa
export RIP_TASK_OUT=/tmp/pb14-out
echo '{"run_id":"rn-x","input":{"url":"http://127.0.0.1:8081/login.php","method":"GET","save_body":false},"budget":{}}' \
  | python3 containerfiles/rip-tool-webresearch/http_inspector.py
# 预期: status=result，data.status_code=200，headers.Server=Apache/2.4.25 (Debian)
podman rm -f pb14-dvwa
```
