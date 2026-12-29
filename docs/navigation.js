;(() => {
    const header = document.querySelector('header')
    const toggle = header.querySelector('.menu-toggle')
    const setOpen = (open) => {
        header.classList.toggle('menu-open', open)
        toggle.setAttribute('aria-expanded', open)
    }
    toggle.onclick = () => setOpen(!header.classList.contains('menu-open'))
    document.addEventListener('click', (event) => {
        if (!toggle.contains(event.target)) setOpen(false)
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
