;(() => {
    const header = document.querySelector('header')
    const toggle = header.querySelector('.menu-toggle')
    const home = document.querySelector('main')
    const downloads = document.getElementById('download')
    const downloadLink = header.querySelector('a[href="#download"]')
    const githubLink = header.querySelector('a[href^="https://github.com/"]')
    const homeTitle = document.title
    const show = (id, smooth = false) => {
        const target = document.getElementById(id) || document.body
        const downloading = target === downloads
        document.body.classList.toggle('downloads', downloading)
        document.title = downloading ? 'Download Agentix for Windows and macOS' : homeTitle
        home.hidden = document.querySelector('footer').hidden = downloadLink.hidden = downloading
        downloads.hidden = githubLink.hidden = !downloading
        target.tabIndex = -1
        target.focus({ preventScroll: true })
        target.scrollIntoView({ behavior: smooth ? 'auto' : 'instant' })
    }

    // Keep the deployment directory, even when hosted under a project subpath.
    const hosted = location.protocol !== 'file:'
    const clean = hosted ? new URL('./', location.href) : new URL(location.pathname, location.href)
    const initial = location.hash.slice(1) || history.state?.section || 'top'
    history.replaceState({ section: initial }, '', clean)
    if (initial !== 'top') show(initial)
    window.addEventListener('popstate', (event) => show(event.state?.section || 'top'))
    const setOpen = (open) => {
        header.classList.toggle('menu-open', open)
        toggle.setAttribute('aria-expanded', open)
    }
    toggle.onclick = () => setOpen(!header.classList.contains('menu-open'))
    document.addEventListener('click', (event) => {
        if (!toggle.contains(event.target)) setOpen(false)
        const link = event.target.closest('a[href^="#"]')
        if (!link || event.defaultPrevented || event.button || event.ctrlKey || event.metaKey || event.shiftKey || event.altKey) return
        const id = link.hash.slice(1)
        if (!document.getElementById(id)) return
        event.preventDefault()
        if (history.state?.section !== id) history.pushState({ section: id }, '', clean)
        show(id, !home.hidden && id !== 'download')
    })
    document.addEventListener('focusin', (event) => {
        if (!header.contains(event.target)) setOpen(false)
    })
    document.addEventListener('keydown', (event) => {
        if (event.key === 'Escape' && header.classList.contains('menu-open')) {
            setOpen(false)
            toggle.focus()
        }
    })
    const pin = () => header.classList.toggle('floating', scrollY > 34)
    window.addEventListener('scroll', pin, { passive: true })
    pin()
})()
