import { readdirSync, statSync, rmSync, existsSync } from 'node:fs'
import { join, dirname } from 'node:path'
import { fileURLToPath } from 'node:url'

const dryRun = process.argv.includes('--dry-run')
const targetRoot = join(dirname(fileURLToPath(import.meta.url)), '..', 'apps/desktop/src-tauri/target')
const HOUR = 3600_000
const KEEP_SESSIONS = 2
const KEEP_UNITS = 1
const KEEP_INCREMENTAL = 1

let freedBytes = 0
let removedCount = 0
let failedCount = 0

function formatSize(n) {
  if (n >= 1024 ** 3) return `${(n / 1024 ** 3).toFixed(2)}G`
  if (n >= 1024 ** 2) return `${(n / 1024 ** 2).toFixed(1)}M`
  if (n >= 1024) return `${(n / 1024).toFixed(0)}K`
  return `${n}B`
}

function latestMtime(path, depth = 0) {
  let latest = 0
  let st
  try {
    st = statSync(path)
  } catch {
    return latest
  }
  latest = st.mtimeMs
  if (!st.isDirectory() || depth > 8) return latest
  let entries
  try {
    entries = readdirSync(path, { withFileTypes: true })
  } catch {
    return latest
  }
  for (const e of entries) {
    if (e.isSymbolicLink()) continue
    const t = latestMtime(join(path, e.name), depth + 1)
    if (t > latest) latest = t
  }
  return latest
}

function dirSize(path) {
  let total = 0
  let st
  try {
    st = statSync(path)
  } catch {
    return 0
  }
  if (st.isFile()) return st.size
  if (!st.isDirectory()) return 0
  let entries
  try {
    entries = readdirSync(path, { withFileTypes: true })
  } catch {
    return 0
  }
  for (const e of entries) {
    if (e.isSymbolicLink()) continue
    total += dirSize(join(path, e.name))
  }
  return total
}

function remove(path, reason) {
  const size = dirSize(path)
  try {
    if (!dryRun) rmSync(path, { recursive: true, force: true, maxRetries: 5, retryDelay: 200 })
    freedBytes += size
    removedCount++
    console.log(`  [${dryRun ? 'dry' : 'del'}] ${reason}: ${path} (${formatSize(size)})`)
  } catch (err) {
    failedCount++
    console.warn(`  [skip] ${path}: ${err.code ?? err.message}`)
  }
}

function keepNewest(dirs, keep) {
  if (dirs.length <= keep) return []
  dirs.sort((a, b) => b.mtime - a.mtime)
  return dirs.slice(keep).map((d) => d.full)
}

function pruneBuildUnits(buildDir) {
  if (!existsSync(buildDir)) return
  let crates
  try {
    crates = readdirSync(buildDir, { withFileTypes: true })
  } catch {
    return
  }
  for (const crate of crates) {
    if (!crate.isDirectory()) continue
    const crateDir = join(buildDir, crate.name)
    let units
    try {
      units = readdirSync(crateDir, { withFileTypes: true }).filter((e) => e.isDirectory())
    } catch {
      continue
    }
    const list = units.map((u) => ({ full: join(crateDir, u.name), mtime: latestMtime(join(crateDir, u.name)) }))
    for (const stale of keepNewest(list, KEEP_UNITS)) remove(stale, 'stale build unit')
  }
}

function incrementalCrateName(name) {
  const i = name.lastIndexOf('-')
  if (i <= 0) return name
  const suffix = name.slice(i + 1)
  return /^[a-z0-9]{8,}$/.test(suffix) ? name.slice(0, i) : name
}

function pruneIncrementalDirs(incrementalDir) {
  if (!existsSync(incrementalDir)) return
  let entries
  try {
    entries = readdirSync(incrementalDir, { withFileTypes: true })
  } catch {
    return
  }
  const groups = new Map()
  for (const e of entries) {
    if (!e.isDirectory()) continue
    const key = incrementalCrateName(e.name)
    const full = join(incrementalDir, e.name)
    const list = groups.get(key) ?? []
    list.push({ full, mtime: latestMtime(full) })
    groups.set(key, list)
  }
  for (const list of groups.values()) {
    for (const stale of keepNewest(list, KEEP_INCREMENTAL)) remove(stale, 'stale incremental dir')
  }
}

function pruneUnitOut(unitDir) {
  const out = join(unitDir, 'out')
  if (!existsSync(out)) return
  let entries
  try {
    entries = readdirSync(out, { withFileTypes: true })
  } catch {
    return
  }
  const now = Date.now()

  const sessions = new Map()
  for (const e of entries) {
    if (!e.isFile()) continue
    if (!e.name.endsWith('.rcgu.o')) continue
    const parts = e.name.slice(0, -'.rcgu.o'.length).split('.')
    if (parts.length < 3) continue
    const session = parts[parts.length - 1]
    const full = join(out, e.name)
    let mtime = 0
    try {
      mtime = statSync(full).mtimeMs
    } catch {
      continue
    }
    const s = sessions.get(session) ?? { session, files: [], mtime: 0 }
    s.files.push(full)
    if (mtime > s.mtime) s.mtime = mtime
    sessions.set(session, s)
  }
  const ordered = [...sessions.values()].sort((a, b) => b.mtime - a.mtime)
  for (const stale of ordered.slice(KEEP_SESSIONS)) {
    for (const f of stale.files) remove(f, 'stale incremental session')
  }

  for (const e of entries) {
    if (!e.isDirectory()) continue
    const isTmp = /^\.tmp.*\.temp-archive$/.test(e.name) || /^rmeta/.test(e.name) || /^rustc/.test(e.name)
    if (!isTmp) continue
    const full = join(out, e.name)
    if (latestMtime(full) > now - HOUR) continue
    remove(full, 'stale scratch dir')
  }
}

function pruneProfile(profileDir) {
  if (!existsSync(profileDir)) return
  console.log(`profile: ${profileDir}`)

  const buildDir = join(profileDir, 'build')
  pruneBuildUnits(buildDir)

  if (existsSync(buildDir)) {
    for (const crate of readdirSync(buildDir, { withFileTypes: true })) {
      if (!crate.isDirectory()) continue
      const crateDir = join(buildDir, crate.name)
      const units = readdirSync(crateDir, { withFileTypes: true }).filter((e) => e.isDirectory())
      for (const u of units) pruneUnitOut(join(crateDir, u.name))
    }
  }

  pruneIncrementalDirs(join(profileDir, 'incremental'))
}

try {
  for (const profile of ['debug', 'release']) pruneProfile(join(targetRoot, profile))
  console.log(`\n${dryRun ? 'would free' : 'freed'} ${formatSize(freedBytes)} (${removedCount} items${failedCount ? `, ${failedCount} skipped` : ''})`)
} catch (err) {
  console.warn(`prune skipped: ${err.message}`)
}
