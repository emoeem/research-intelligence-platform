#!/usr/bin/env node
/**
 * RTIS 检索回归 bench —— 对照组：Rust `rtis-search`（jieba + FTS5 bm25）vs 旧 JS 实现。
 *
 * 为什么两套 bench 并存：
 *   `bench_search.mjs` 量的是 `rtis-bridge.js` 的手写打分（LIKE 扫表 + 覆盖率门禁 +
 *   SAT 饱和）。本文件量的是替换后的实现。两者跑**同一份语料、同一批查询、同一判据**，
 *   才能回答「换了引擎是变好还是变坏」——只跑新的等于没有回归证据。
 *
 * 用法：
 *   node integrations/rtis/bench_v2.mjs                  # 人类可读
 *   node integrations/rtis/bench_v2.mjs --json           # 机读
 *   RTIS_KB=/tmp/kb-v2.db RTIS_BIN=target/debug/rtis-search node integrations/rtis/bench_v2.mjs
 *
 * 前置：目标库必须先建索引
 *   echo '{"cmd":"rebuild"}' | ./target/debug/rtis-search <db>
 */
import { execFileSync } from 'node:child_process'
import { dirname, join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { existsSync } from 'node:fs'

const HERE = dirname(fileURLToPath(import.meta.url))
const ROOT = join(HERE, '..', '..')
const KB = process.env.RTIS_KB || join(HERE, 'knowledge.db')
const BIN = process.env.RTIS_BIN || join(ROOT, 'target', 'release', 'rtis-search')
/* 排序参数覆盖：改 Rust 里的 DEFAULT_* 前先用它扫，避免「改一次编译一次」瞎猜。 */
const OVERRIDES = {}
for (const k of ['title_bonus', 'max_weight', 'min_should_match', 'per_group_limit']) {
  const v = process.env[`RTIS_${k.toUpperCase()}`]
  if (v !== undefined && v !== '') OVERRIDES[k] = Number(v)
}
const K = Number(process.env.BENCH_K || 5)

/** 与 bench_search.mjs 完全一致的正样本（同一判据才能对比） */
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

/** 与 bench_search.mjs 完全一致的负样本：必须 0 条 */
const NEGATIVE = [
  '拜占庭容错 区块链共识',
  '量子退火 超导磁通',
  'phyllotaxis spiral in sunflower',
]

if (!existsSync(BIN)) {
  console.error(`找不到 rtis-search 二进制：${BIN}\n先跑 cargo build -p rtis-search --bin rtis-search`)
  process.exit(1)
}

function call(req) {
  const out = execFileSync(BIN, [KB], { input: JSON.stringify({ ...req, ...OVERRIDES }), encoding: 'utf8' })
  const parsed = JSON.parse(out.trim())
  if (!parsed.ok) throw new Error(`rtis-search 返回失败: ${out}`)
  return parsed
}

const stats = call({ cmd: 'stats' })
if (stats.indexed === -1) {
  console.error(`库 ${KB} 里没有 ${stats.table} 索引。先跑：echo '{"cmd":"rebuild"}' | ${BIN} ${KB}`)
  process.exit(1)
}

const rows = []
let hits = 0
let rr = 0
const lat = []

for (const c of POSITIVE) {
  const t0 = process.hrtime.bigint()
  const r = call({ cmd: 'search', q: c.q, limit: K })
  const ms = Number(process.hrtime.bigint() - t0) / 1e6
  lat.push(ms)
  const ids = r.items.map((i) => Number(i.id))
  const rank = c.want.length === 0 ? null : ids.findIndex((id) => c.want.includes(id))
  const hit = rank === null ? null : rank >= 0
  if (hit === true) {
    hits += 1
    rr += 1 / (rank + 1)
  }
  rows.push({ q: c.q, want: c.want, ids, hit, rank, terms: r.terms, ms: Number(ms.toFixed(1)) })
}

const negRows = []
let falsePos = 0
for (const q of NEGATIVE) {
  const t0 = process.hrtime.bigint()
  const r = call({ cmd: 'search', q, limit: K })
  const ms = Number(process.hrtime.bigint() - t0) / 1e6
  lat.push(ms)
  const n = r.items.length
  if (n > 0) falsePos += 1
  negRows.push({ q, n, ids: r.items.map((i) => Number(i.id)), terms: r.terms, ms: Number(ms.toFixed(1)) })
}

const scored = rows.filter((r) => r.hit !== null)
lat.sort((a, b) => a - b)
const summary = {
  engine: 'rtis-search (jieba-rs + FTS5 bm25)',
  kb: KB,
  k: K,
  indexed: stats.indexed,
  poc_total: stats.poc_total,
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
  console.log(`\nRTIS bench v2  engine=${summary.engine}  kb=${KB}  K=${K}  indexed=${stats.indexed}\n`)
  console.log(pad('query', 34) + pad('hit', 6) + pad('rank', 6) + pad('ms', 7) + 'top ids')
  for (const r of rows) {
    console.log(
      pad(r.q.slice(0, 33), 34)
      + pad(r.hit === null ? 'n/a' : r.hit ? 'Y' : 'N', 6)
      + pad(r.rank === null ? '-' : r.rank + 1, 6)
      + pad(r.ms, 7)
      + r.ids.slice(0, 3).join(','),
    )
  }
  console.log('\n负样本（必须 0 条）：')
  for (const r of negRows) console.log(`  ${r.n === 0 ? 'OK ' : 'LEAK'} n=${r.n}  ${r.q}  ${r.ids.join(',')}`)
  console.log('\n' + JSON.stringify(summary, null, 2))
}
