for (const button of document.querySelectorAll('.terminal button')) {
    button.onclick = async () => {
        const code = button.previousElementSibling
        try {
            await navigator.clipboard.writeText(code.textContent)
            button.textContent = 'Copied!'
        } catch {
            const range = document.createRange()
            range.selectNodeContents(code)
            getSelection().removeAllRanges()
            getSelection().addRange(range)
            button.textContent = 'Select & copy'
        }
        setTimeout(() => (button.textContent = 'Copy'), 2000)
    }
}
window.addEventListener(
    'scroll',
    () => document.querySelector('header').classList.toggle('floating', scrollY > 34),
    { passive: true }
)
