(async () => {
  // Riot's page signs itself in and keeps its support token in sessionStorage; that can take a while on a busy PC. The
  // page's own token is taken when it appears; from 6 s on the exchange is also tried here. Only 'login_required', or
  // 40 s with nothing, means "sign in".
  const t0 = Date.now(), wait = (ms) => new Promise((r) => setTimeout(r, ms))
  const read = (k) => { try { const v = sessionStorage.getItem(k); if (!v) return null; try { const j = JSON.parse(v); return typeof j === 'string' ? j : v } catch { return v } } catch { return null } }
  const run = async () => {
    let jwt = null, puuid = null, st = null, ls = 0, last = 0, tries = 0
    while (Date.now() - t0 < 40000) {
      st = window.xsso && typeof window.xsso.state === 'function' ? window.xsso.state() : null
      const own = read('__support-token')
      if (own) { jwt = own; puuid = read('__support-puuid'); break }
      if (st === 'login_required' && Date.now() - t0 > 3000) return { ok: false, code: 'signin', why: 'xsso login_required' }
      const settled = st === 'set' || st === 'unchanged' || st === 'limited'
      if ((settled || Date.now() - t0 > 6000) && Date.now() - last > 2500) {
        last = Date.now(); tries++
        try {
          const login = await fetch('$API/api/v2/auth/login', { method: 'POST', credentials: 'include' })
          ls = login.status
          const auth = login.ok ? await login.json().catch(() => null) : null
          if (auth && typeof auth.jwt === 'string' && auth.jwt) { jwt = auth.jwt; puuid = auth.user && auth.user.puuid; break }
        } catch { ls = -1 }
      }
      await wait(400)
    }
    const why = `xsso=${st} login=${ls} tries=${tries} ${Math.round((Date.now() - t0) / 1000)}s`
    if (!jwt) return { ok: false, code: ls >= 500 ? 'http' : 'signin', status: ls > 0 ? ls : undefined, why }
    let res = null
    for (let i = 0; i < 2 && !(res && res.ok); i++) {
      res = await fetch('$API/api/v1/sspd/valorant_purchase_history', { credentials: 'omit', headers: { 'X-Riot-Support-Token': jwt } }).catch(() => null)
      if (!res || res.status >= 500) await wait(1500)
    }
    if (!res) return { ok: false, code: 'http', why: why + ' history threw' }
    if (!res.ok) {
      const e = await res.json().catch(() => ({}))
      return { ok: false, code: e && e.errorCode === 'EMAIL_NOT_VERIFIED' ? 'email' : 'http', status: res.status, why: `${why} history ${res.status}` }
    }
    return { ok: true, puuid, body: await res.json(), why }
  }
  const r = await run().catch((e) => ({ ok: false, code: 'http', why: String(e) }))
  window.ipc.postMessage(JSON.stringify(r))
})()
