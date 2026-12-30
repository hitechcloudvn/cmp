// Màn đầu của ứng dụng: chọn hệ thống, mở khoá, rồi chuyển sang giao diện khách hoặc quản trị.
(() => {
  const vi = !(localStorage.getItem('cmp_lang') || navigator.language || 'vi').startsWith('en')
  const T = (a, b) => (vi ? a : b)
  const app = document.getElementById('app'), conf = window.HCMP || {}, invoke = window.__TAURI__?.core?.invoke, hm = window.hcmpNative
  const phone = /Android|iPhone|iPad|OpenHarmony/.test(navigator.userAgent) || (navigator.maxTouchPoints > 1 && /Mac/.test(navigator.platform))
  let list = []
  try { list = JSON.parse(localStorage.getItem('cmp_servers') || '[]') } catch { list = [] }
  if (!Array.isArray(list)) list = []
  if (conf.server && !list.some(x => x.url === conf.server && x.role === conf.role)) list.unshift({ url: conf.server, role: conf.role, name: 'HiTechCloud', fixed: true })
  const store = () => localStorage.setItem('cmp_servers', JSON.stringify(list))
  const h = (tag, props, ...kids) => { const e = document.createElement(tag); for (const [k, v] of Object.entries(props || {})) k.startsWith('on') ? e.addEventListener(k.slice(2), v) : k in e ? (e[k] = v) : e.setAttribute(k, v); e.append(...kids.filter(k => k != null && k !== false)); return e }
  const show = (...l) => app.replaceChildren(...l.filter(Boolean))
  const lan = u => /^http:\/\/(localhost|127\.|10\.|192\.168\.|172\.(1[6-9]|2\d|3[01])\.)/.test(u)
  function norm(s) {
    s = s.trim(); if (!/^https?:\/\//i.test(s)) s = 'https://' + s
    const u = new URL(s)
    if (u.protocol !== 'https:' && !lan(u.origin)) throw new Error(T('Địa chỉ phải dùng https.', 'The address must use https.'))
    return { url: u.origin, role: u.searchParams.get('hcmp') === 'admin' ? 'admin' : u.searchParams.has('hcmp') ? 'client' : null }
  }
  function go(x) {
    localStorage.setItem('cmp_server', x.url); localStorage.setItem('cmp_last', x.url + '|' + x.role)
    location.assign((x.role === 'admin' ? 'admin' : 'portal') + '/index.html')
  }
  async function check(url) {
    const c = new AbortController(), t = setTimeout(() => c.abort(), 12000)
    try { const r = await fetch(url + '/api/public/config', { signal: c.signal }); const j = await r.json(); if (!j.brand) throw 0; return j.brand.name || 'HiTechCloud' }
    catch { throw new Error(T('Không tìm thấy HiTechCloud CMP ở địa chỉ này. Kiểm tra địa chỉ và mạng.', 'No HiTechCloud CMP found at this address. Check the address and your connection.')) }
    finally { clearTimeout(t) }
  }
  async function add(url, role) { const name = await check(url), x = { url, role, name }, i = list.findIndex(y => y.url === url && y.role === role); if (i < 0) list.push(x); else Object.assign(list[i], x); store(); go(x) }
  const bio = {
    async ok() { try { return hm ? await hm.bioReady() : !!(invoke && phone && (await invoke('plugin:biometric|status')).isAvailable) } catch { return false } },
    async ask() { const why = T('Mở khoá HiTechCloud', 'Unlock HiTechCloud'); if (hm) { if (!(await hm.bio(why))) throw new Error('no') } else await invoke('plugin:biometric|authenticate', { reason: why, allowDeviceCredential: true }) },
  }
  async function scan() {
    if (hm) return hm.scan()
    let p = await invoke('plugin:barcode-scanner|check_permissions'); if (p.camera !== 'granted') p = await invoke('plugin:barcode-scanner|request_permissions')
    if (p.camera !== 'granted') throw new Error(T('Ứng dụng chưa được phép dùng máy ảnh.', 'The app is not allowed to use the camera.'))
    return (await invoke('plugin:barcode-scanner|scan', { formats: ['QR_CODE'], windowed: false })).content
  }
  function form(back) {
    const url = h('input', { type: 'text', name: 'url', required: true, placeholder: 'my.example.com', autocapitalize: 'none', autocomplete: 'off', spellcheck: false, inputMode: 'url' })
    const err = h('p', { className: 'err', role: 'alert' }), ok = h('button', { className: 'btn pri' }, T('Kết nối', 'Connect'))
    const r = (v, l, on) => h('label', {}, h('input', { type: 'radio', name: 'role', value: v, checked: on }), l)
    const f = h('form', { className: 'box', onsubmit: async e => { e.preventDefault(); err.textContent = ''; ok.disabled = true; try { await add(norm(url.value).url, f.elements.role.value) } catch (x) { err.textContent = x.message || T('Địa chỉ chưa đúng.', 'Invalid address.') } ok.disabled = false } },
      h('label', {}, T('Địa chỉ hệ thống', 'System address'), url), h('div', { className: 'seg' }, r('client', T('Khách hàng', 'Customer'), true), r('admin', T('Quản trị', 'Administrator'))), err,
      h('div', { className: 'row' }, ok, (hm || (invoke && phone)) && h('button', { type: 'button', className: 'btn', onclick: async () => { err.textContent = ''; try { const n = norm(String(await scan())); await add(n.url, n.role || f.elements.role.value) } catch (x) { err.textContent = x?.message || String(x) } } }, T('Quét mã', 'Scan code'))))
    show(h('h1', {}, T('Nối tới hệ thống của bạn', 'Connect to your system')), h('p', {}, T('Nhập địa chỉ trang khách hàng hoặc trang quản trị. Mã QR nằm trong mục Tài khoản, phần Bảo mật.', 'Enter the address of the customer or admin site. The QR code is under Account, Security.')), f, back && h('button', { className: 'btn x', onclick: home }, T('Quay lại', 'Back')))
  }
  async function home() {
    if (!list.length) return form(false)
    const can = await bio.ok()
    show(h('h1', {}, T('Chọn hệ thống', 'Choose a system')), h('div', { className: 'box' }, ...list.map(x => h('div', { className: 'item' }, h('button', { onclick: () => go(x) }, h('b', {}, x.name), h('span', {}, (x.role === 'admin' ? T('Quản trị', 'Administrator') : T('Khách hàng', 'Customer')) + ' · ' + new URL(x.url).host)),
      !x.fixed && h('button', { className: 'btn x', onclick: () => { if (!confirm(T('Bỏ hệ thống này khỏi ứng dụng?', 'Remove this system from the app?'))) return; list = list.filter(y => y !== x); store(); localStorage.removeItem((x.role === 'admin' ? 'cmp_admin:' : 'cmp_portal:') + x.url); home() } }, T('Bỏ', 'Remove'))))),
      h('button', { className: 'btn', onclick: () => form(true) }, T('Thêm hệ thống', 'Add a system')),
      can && h('label', { className: 'chk' }, h('input', { type: 'checkbox', checked: localStorage.getItem('cmp_lock') === '1', onchange: async e => { try { await bio.ask(); localStorage.setItem('cmp_lock', e.target.checked ? '1' : '0') } catch { e.target.checked = !e.target.checked } } }), T('Khoá ứng dụng bằng vân tay, khuôn mặt hoặc mã máy', 'Lock the app with fingerprint, face or device passcode')))
  }
  async function start() {
    if (localStorage.getItem('cmp_lock') === '1') {
      const open = async () => { try { await bio.ask(); next() } catch { /* giữ khoá */ } }
      show(h('h1', {}, T('Ứng dụng đang khoá', 'The app is locked')), h('button', { className: 'btn pri', onclick: open }, T('Mở khoá', 'Unlock'))); return open()
    }
    next()
  }
  function next() {
    const last = localStorage.getItem('cmp_last'), x = list.find(y => y.url + '|' + y.role === last) || (list.length === 1 ? list[0] : null)
    if (x && !new URLSearchParams(location.search).has('pick')) go(x); else home()
  }
  start()
})()
