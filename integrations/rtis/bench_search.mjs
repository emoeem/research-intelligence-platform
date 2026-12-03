#!/usr/bin/env node
/**
 * RTIS 检索回归 bench（P0-2 用）。
 *
 * 为什么要有它：rtis-bridge.js 顶部写着「改权重必须同步跑 bench 回归」，而仓库里
 * 一直没有 bench。没有基线就没有「放宽门禁后负样本没漏进来」的证据。
 *
 * 用法：
 *   node integrations/rtis/bench_search.mjs            # 人类可读表
 *   node integrations/rtis/bench_search.mjs --json     # 机器可读
 *   RTIS_MIN_TEXT=0.30 node integrations/rtis/bench_search.mjs   # 对照组
 *
 * 判据：
 *   · 正样本：期望 id 必须出现在前 K 条（默认 K=5），且排名越靠前越好；
 *   · 负样本：必须 0 条（任何返回都算漏闸）；
 *   · 输出 Recall@K / MRR / 负样本误召回率 / p50 延迟，便于逐版对比。
 */
import { dirname, join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { rtisBridgeFor } from './rtis-bridge.js'

const HERE = dirname(fileURLToPath(import.meta.url))
const KB = process.env.RTIS_KB || join(HERE, 'knowledge.db')
const K = Number(process.env.BENCH_K || 5)

/** 正样本：query → 期望命中的 poc id（可多个，任一命中即算命中该 query） */
const POSITIVE = [
  { q: '图片上传', want: [900080] },
  { q: '文件上传绕过 getshell', want: [900080] },
  { q: '上传重编码 webshell', want: [900080] },
  { q: '签名 URL 不绑定身份', want: [900075] },
  { q: '422 是请求体校验不是缺鉴权', want: [900076] },
  { q: '错误响应当价格预言机', want: [900077] },
  { q: 'Telegram initData 校验 来源 bot', want: [900078] },
  { q: 'ffmpeg SSRF 白名单', want: [900079] },
  { q: '付费墙只护正文不护媒体', want: [900081] },
  { q: '加密响应 明文旁路', want: [81, 900001, 900003] },
  { q: '业务逻辑漏洞 越权 价格篡改', want: [691] },
  { q: '泛微 e-office sql 注入', want: [] },
]

/** 负样本：必须 0 条 */
const NEGATIVE = [
  '拜占庭容错 区块链共识',
  '量子退火 超导磁通',
  'phyllotaxis spiral in sunflower',
]

const bridge = rtisBridgeFor(KB)
if (!bridge.available()) {
  console.error('knowledge.db 不可用或 k_* 表缺失:', KB)
  process.exit(1)
}

const rows = []
let hits = 0
let rr = 0
let lat = []
for (const c of POSITIVE) {
  const t0 = process.hrtime.bigint()
  const r = bridge.search(c.q, { limit: K })
  const ms = Number(process.hrtime.bigint() - t0) / 1e6
  lat.push(ms)
  const ids = r.items.map((i) => Number(i.id))
  const rank = c.want.length === 0 ? null : ids.findIndex((id) => c.want.includes(id))
  const hit = rank === null ? null : rank >= 0
  if (hit === true) { hits += 1; rr += 1 / (rank + 1) }
  rows.push({ q: c.q, want: c.want, ids, hit, rank, cand: r.total_candidates ?? 0, ms: Number(ms.toFixed(1)) })
}

const negRows = []
let falsePos = 0
for (const q of NEGATIVE) {
  const t0 = process.hrtime.bigint()
  const r = bridge.search(q, { limit: K })
  const ms = Number(process.hrtime.bigint() - t0) / 1e6
  lat.push(ms)
  const n = r.items.length
  if (n > 0) falsePos += 1
  negRows.push({ q, n, ids: r.items.map((i) => Number(i.id)), ms: Number(ms.toFixed(1)) })
}

const scored = rows.filter((r) => r.hit !== null)
lat.sort((a, b) => a - b)
const summary = {
  kb: KB,
  k: K,
  min_text: process.env.RTIS_MIN_TEXT ?? '(default)',
  recall_at_k: `${hits}/${scored.length}`,
  recall: Number((hits / scored.length).toFixed(3)),
  mrr: Number((rr / scored.length).toFixed(3)),
  negative_false_positive: `${falsePos}/${NEGATIVE.length}`,
  p50_ms: Number(lat[Math.floor(lat.length / 2)].toFixed(1)),
  max_ms: Number(lat[lat.length - 1].toFixed(1)),
}

if (process.argv.includes('--json')) {
  process.stdout.write(JSON.stringify({ summary, rows, negRows }, null, 2) + '\n')
} else {
  const pad = (s, n) => String(s).padEnd(n)
  console.log(`\nRTIS search bench  kb=${KB}  K=${K}  MIN_TEXT=${summary.min_text}\n`)
  console.log(pad('query', 34) + pad('hit', 6) + pad('rank', 6) + pad('cand', 7) + pad('ms', 7) + 'top ids')
  for (const r of rows) {
    console.log(
      pad(r.q.slice(0, 33), 34)
      + pad(r.hit === null ? 'n/a' : r.hit ? 'Y' : 'N', 6)
      + pad(r.rank === null ? '-' : r.rank + 1, 6)
      + pad(r.cand, 7) + pad(r.ms, 7)
      + r.ids.slice(0, 3).join(','),
    )
  }
  console.log('\n负样本（必须 0 条）：')
  for (const r of negRows) console.log(`  ${r.n === 0 ? 'OK ' : 'LEAK'} n=${r.n}  ${r.q}  ${r.ids.join(',')}`)
  console.log('\n' + JSON.stringify(summary, null, 2))
}
