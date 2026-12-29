const $ = (selector) => document.querySelector(selector)
const blue = '#2877f5'
const orange = '#f47938'
const format = (number) => number.toLocaleString('en-US', { maximumFractionDigits: 2 })
const path = (d, color, width = 3) => `<path d="${d}" stroke="${color}" stroke-width="${width}" fill="none"/>`

const traffic = [77, 72, 74, 60, 63, 52, 40, 44, 55, 49, 50, 37, 29, 33, 23, 27, 42, 37, 26, 28, 15, 19, 9, 6]
let line = 'M0 77'
traffic.forEach((y, i) => {
    if (i) line += ` C${i * 10 - 5} ${traffic[i - 1]} ${i * 10 - 5} ${y} ${i * 10} ${y}`
})
$('#line').innerHTML =
    `<path d="${line}V96H0Z" fill="url(#wash)"/>` +
    path(line, blue) +
    `<circle cx="230" cy="6" r="5" fill="${blue}" stroke="white"/>`
$('#bars').innerHTML = traffic
    .map((y, i) => `<rect x="${i * 10}" y="${y}" width="7" height="${94 - y}" rx="3" fill="${blue}"/>`)
    .join('')
$('#trend').onclick = () => $('#trend').classList.toggle('bar-mode')

// Project a tube around a closed curve. Paint the far faces first.
const canvas = $('canvas')
const ctx = canvas.getContext('2d')
const { sin, cos, PI } = Math
const tau = PI * 2
let twist = false,
    rotation = 0,
    tilt = 0
function mesh() {
    const rows = 72,
        cols = 16
    const grid = [],
        faces = []
    for (let i = 0; i < rows; i++) {
        const u = (tau * i) / rows
        const row = []
        for (let j = 0; j < cols; j++) {
            const v = (tau * j) / cols
            const r = 147 + 64 * cos(v) + (twist ? 34 * cos(3 * u) : 0)
            const x = r * cos(u),
                y = r * sin(u)
            const z = 64 * sin(v) + (twist ? 32 : 66) * sin(2 * u + rotation)
            const a = 0.84 + tilt
            const h = y * cos(a) - z * sin(a)
            row.push([300 + x * 0.89 + h * 0.46, 250 + h * 0.89 - x * 0.46, y * sin(a) + z * cos(a)])
        }
        grid.push(row)
    }
    grid.forEach((row, i) =>
        row.forEach((p, j) => {
            const next = grid[(i + 1) % rows],
                k = (j + 1) % cols
            const points = [p, row[k], next[k], next[j]]
            faces.push({ points, depth: (p[2] + next[k][2]) / 2 })
        })
    )
    ctx.clearRect(0, 0, 600, 500)
    ctx.strokeStyle = '#ef702b'
    ctx.lineWidth = 1.65
    ctx.lineJoin = 'round'
    for (const { points, depth } of faces.sort((a, b) => a.depth - b.depth)) {
        ctx.beginPath()
        for (const [x, y] of points) ctx.lineTo(x, y)
        ctx.closePath()
        ctx.fillStyle = `hsl(28 100% ${94 + depth * 0.026}%)`
        ctx.fill()
        ctx.stroke()
    }
}
$('#shape').onclick = () => {
    twist = !twist
    mesh()
}
canvas.onpointermove = (event) => {
    tilt = (event.offsetY / canvas.clientHeight - 0.5) * 0.8
    mesh()
}
canvas.onpointerleave = () => {
    tilt = 0
    mesh()
}

const scenes = [
    {
        title: 'Studio launch',
        chart: 'Project timeline',
        inputs: [
            ['Design', 2, 10, 5, ' days'],
            ['Build', 4, 14, 9, ' days'],
        ],
        prompts: ['Add a three-day beta before launch.', 'Remove the beta and launch after testing.'],
    },
    {
        title: 'Planetary motion',
        chart: 'A solar system in miniature',
        inputs: [
            ['Orbit radius', 1, 5, 3, ' AU'],
            ['Playback', 1, 8, 3, '×'],
        ],
        prompts: ['Add a second planet at 2 AU.', 'Hide the orange planet.'],
    },
    {
        title: 'Generative art',
        chart: 'Harmonic patterns',
        inputs: [
            ['Petals', 3, 20, 9],
            ['Depth', 1, 10, 7],
        ],
        prompts: ['Layer the pattern in color.', 'Show just the original curve.'],
    },
    {
        title: 'Gravity lab',
        chart: 'A throw on Earth',
        inputs: [
            ['Angle', 10, 80, 40, '°'],
            ['Speed', 10, 35, 25, ' m/s'],
        ],
        prompts: ['Compare that throw on the Moon.', 'Back to Earth only.'],
    },
]
const tabs = [...document.querySelectorAll('.tabs button')]
const side = $('#side')
const toggleSidebar = (open) => {
    $('#sideToggle').setAttribute('aria-expanded', open)
    side.inert = !open
    $('.window').classList.toggle('expanded', open)
}
$('#sideToggle').onclick = () => toggleSidebar(side.inert)
$('#saved').replaceChildren(
    ...scenes.map(({ title }, i) => {
        const button = document.createElement('button')
        button.textContent = title
        button.onclick = () => {
            choose(i)
            toggleSidebar(false)
            $('#sideToggle').focus()
        }
        return button
    })
)
$('.window').addEventListener('keydown', (e) => {
    if (e.key === 'Escape') {
        toggleSidebar(false)
        $('#sideToggle').focus()
    }
})
let active = 0,
    alternate = false,
    paused = matchMedia('(prefers-reduced-motion: reduce)').matches
function choose(index) {
    active = index
    alternate = false
    tabs.forEach((tab, i) => tab.setAttribute('aria-pressed', i === active))
    Array.from($('#saved').children).forEach((el, i) => el.setAttribute('aria-pressed', i === active))
    const scene = scenes[index]
    $('#title').textContent = scene.title
    $('#inputs').innerHTML = scene.inputs
        .map(
            ([name, min, max, value]) =>
                `<label>${name}<output></output><input type="range" aria-label="${name}" min="${min}" max="${max}" value="${value}"></label>`
        )
        .join('')
    render(true)
}
const curve = (fn) =>
    Array.from({ length: 321 }, (_, i) => (i ? 'L' : 'M') + i * 2 + ' ' + fn(i / 320).toFixed(2)).join('')
function render(animate = false) {
    const scene = scenes[active]
    const [a, b] = [...document.querySelectorAll('#inputs input')].map((input, i) => {
        input.style.setProperty(
            '--progress',
            ((input.value - input.min) / (input.max - input.min)) * 100 + '%'
        )
        input.previousElementSibling.value = input.value + (scene.inputs[i][4] || '')
        return Number(input.value)
    })
    $('#question').textContent = scene.prompts[Number(alternate)]
    $('#chartTitle').textContent = scene.chart
    $('#chart').classList.toggle('timeline', active === 0)
    let graph = '',
        heading,
        description,
        metric
    if (active === 0) {
        const phases = [
            ['Design', a],
            ['Build', b],
            ['Test', 4],
            ...(alternate ? [['Beta', 3]] : []),
            ['Launch', 1],
        ]
        const days = phases.reduce((count, row) => count + row[1], 0)
        const unit = 500 / 35
        for (let i = 0; i < 5; i++) {
            const x = 125 + i * 100
            graph +=
                '<text x="' +
                x +
                '" y="19" font-size="15" fill="#657287">Week ' +
                (i + 1) +
                '</text>' +
                path('M' + x + ' 33V245', '#e4e9f2', 1)
        }
        let start = 0
        phases.forEach(([label, length], i) => {
            const y = 43 + i * (alternate ? 41 : 51)
            graph +=
                '<text x="0" y="' +
                (y + 19) +
                '" font-size="17" fill="#283347">' +
                label +
                '</text><rect x="' +
                (125 + start * unit) +
                '" y="' +
                y +
                '" width="' +
                unit * length +
                '" height="26" rx="6" fill="' +
                ['#b9d5ff', '#4086ff', '#82aefb', '#2359c6', '#fe985f'][i] +
                '"/>'
            start += length
        })
        heading = 'Team budget'
        description =
            'At $600 per working day, this ' +
            days +
            '-day plan ' +
            (alternate ? 'includes a private beta.' : 'goes straight from testing to launch.')
        metric = '$' + format(days * 600)
    } else if (active === 1) {
        const orbit = (r) =>
            `M${320 - r * 56} 124a${56 * r} ${22 * r} 0 1 0 ${112 * r} 0a${56 * r} ${22 * r} 0 1 0 -${112 * r} 0`
        for (let i = 1; i <= 5; i++) graph += path(orbit(i), i === a ? blue : '#dae3f3', i === a ? 2 : 1.5)
        graph +=
            '<defs><radialGradient id="sun"><stop stop-color="#fff5a8"/><stop offset="1" stop-color="#ffac32"/></radialGradient></defs><circle cx="320" cy="124" r="18" fill="url(#sun)" style="filter:drop-shadow(0 0 12px #ffba44)"/>'
        function planet(radius, color, offset) {
            const duration = (4 * radius ** 1.5) / b
            return `<circle r="10" stroke="white" stroke-width="2" fill="${color}" class="planet" style="offset-path:path('${orbit(radius)}');offset-distance:${offset}%;animation-duration:${duration}s;animation-delay:-${(duration * offset) / 100}s"/>`
        }
        graph += planet(a, blue, 18)
        if (alternate) graph += planet(2, orange, 65)
        heading = 'How long is a year?'
        description =
            'Move the blue planet farther from a Sun-like star. A wider orbit takes longer to complete.' +
            (alternate
                ? ' The orange planet takes 2.83 Earth years.'
                : ' One AU is the average Earth–Sun distance.')
        metric = format(a ** 1.5) + (a === 1 ? ' Earth year' : ' Earth years')
    } else if (active === 2) {
        const layers = alternate ? 8 : 1
        for (let i = 0; i < layers; i++) {
            const d = Array.from({ length: 721 }, (_, j) => {
                const t = (tau * j) / 720
                const r = (68 + 4.8 * b * cos(a * t + i * 0.45)) * (1 - i * 0.045)
                return (j ? 'L' : 'M') + (320 + r * cos(t)).toFixed(2) + ' ' + (124 + r * sin(t)).toFixed(2)
            }).join('')
            graph += `<path class="petals" pathLength="1" d="${d}" stroke="${alternate ? 'hsl(' + (220 + i * 22) + ' 85% 58%)' : blue}" stroke-width="${alternate ? 1.8 : 3}" style="animation-delay:${i * 0.06}s"/>`
        }
        heading = 'Drawing with cosine'
        description =
            'Each pulse changes the radius as the pen turns. Adjust the depth to push the petals farther apart.' +
            (alternate ? ' Each new layer shifts the phase.' : '')
        metric = a + ' petals'
    } else {
        const theta = (a * PI) / 180
        const range = (g) => (b * b * sin(2 * theta)) / g
        const scale = Math.min(
            580 / range(alternate ? 1.62 : 9.81),
            205 / ((b * b * sin(theta) ** 2) / (2 * (alternate ? 1.62 : 9.81)))
        )
        graph = path('M12 230H628', '#cdd6e3', 2)
        function flight(g, color) {
            const x = range(g) * scale
            const d = `M30 230 Q${30 + x / 2} ${230 - (x * Math.tan(theta)) / 2} ${30 + x} 230`
            return (
                path(d, color) +
                `<circle class="trace" r="7" fill="${color}" style="offset-path:path('${d}')"/>`
            )
        }
        if (alternate) graph += flight(1.62, orange)
        graph += flight(9.81, blue)
        heading = alternate ? 'Six times farther' : 'Launch distance'
        $('#chartTitle').textContent = alternate ? 'Earth vs. Moon' : 'A throw on Earth'
        description =
            'Ignoring air resistance, a 45° launch gives the greatest range.' +
            (alternate
                ? ' With weaker gravity, the same throw travels ' +
                  format(range(1.62)) +
                  ' m on the Moon (orange).'
                : ' Change the angle and watch where the ball lands.')
        metric = format(range(9.81)) + ' m on Earth'
    }
    $('#chart').innerHTML = graph
    $('#chart').setAttribute('aria-label', scene.chart + ' – ' + metric)
    $('aside').innerHTML = `<h3>${heading}</h3><p>${description}</p><strong>${metric}</strong>`
    if (animate && !paused) {
        $('#chart').animate([{ clipPath: 'inset(0 100% 0 0)' }, { clipPath: 'inset(0)' }], {
            duration: 620,
            easing: 'ease-out',
        })
        $('aside').animate(
            [
                { opacity: 0, translate: '0 10px' },
                { opacity: 1, translate: '0' },
            ],
            400
        )
    }
}
tabs.forEach((tab, i) => (tab.onclick = () => choose(i)))
$('#inputs').oninput = () => render()
$('#send').onclick = () => {
    alternate = !alternate
    render(true)
}
$('#reset').onclick = () => choose(active)
$('#question').onclick = () => $('#send').click()
$('.tools select').onchange = (event) => {
    $('#agentLogo').src = 'assets/' + event.target.value.toLowerCase() + '.svg'
    $('#send').style.background = event.target.value === 'Claude' ? orange : blue
    render(true)
}
choose(0)

let frame,
    last = 0,
    visible = false
function spin(now) {
    if (now - last > 42) {
        rotation += 0.018
        mesh()
        last = now
    }
    frame = requestAnimationFrame(spin)
}
function updateMotion() {
    cancelAnimationFrame(frame)
    document.documentElement.classList.toggle('paused', paused)
    $('#motion').textContent = paused ? 'Enable motion' : 'Pause motion'
    if (visible && !paused) frame = requestAnimationFrame(spin)
}
$('#motion').onclick = () => {
    paused = !paused
    updateMotion()
}
mesh()
updateMotion()
new IntersectionObserver(([entry]) => {
    visible = entry.isIntersecting
    updateMotion()
}).observe(canvas)
const reveal = new IntersectionObserver((entries) => {
    for (const entry of entries)
        if (entry.isIntersecting) {
            entry.target.classList.add('reveal')
            reveal.unobserve(entry.target)
        }
})
for (const group of [
    '.tabs button',
    '.workspace>*',
    '.prompt',
    '.block h2',
    '.bench',
    '.pair',
    '.flow-grid > div',
    '.eyebrow',
    '.lead',
    '.formats button',
    '.example',
    'article',
    'details',
    '#start > :not(img)',
    '.footlinks > *',
    '.word span',
]) {
    document.querySelectorAll(group).forEach((el, index) => {
        const delay = el.matches('h2,.lead') ? 0 : (index % 6) * (group === '.word span' ? 68 : 105)
        el.style.setProperty('--delay', delay + 'ms')
        reveal.observe(el)
    })
}

for (let n = 0; n < 19; n++) {
    const strand = document.createElementNS('http://www.w3.org/2000/svg', 'path')
    strand.setAttribute(
        'd',
        `M-20 ${290 + n * 10} C310 ${680 - n * 4} 365 ${390 + n * 8} 670 ${432 + n * 5} S1130 ${725 - n * 7} 1460 ${210 + n * 12}`
    )
    $('#strands').append(strand)
    if (n % 6 === 0) {
        const pulse = document.createElementNS(strand.namespaceURI, 'circle')
        pulse.setAttribute('r', '4')
        pulse.setAttribute('class', 'pulse')
        pulse.style.offsetPath = `path('${strand.getAttribute('d')}')`
        pulse.style.animationDelay = `-${n * 0.39}s`
        $('#strands').append(pulse)
    }
}

for (const item of document.querySelectorAll('details')) {
    let animation
    const summary = item.querySelector('summary')
    const answer = document.createElement('div')
    answer.className = 'answer'
    answer.append(item.querySelector('p'))
    item.append(answer)
    summary.onclick = (event) => {
        event.preventDefault()
        const opening = !item.open || item.classList.contains('closing')
        const height = item.open ? answer.getBoundingClientRect().height : 0
        if (animation) {
            animation.onfinish = null
            animation.cancel()
        }
        if (paused) {
            item.open = opening
            item.classList.remove('closing')
            return
        }
        item.open = true
        item.classList.toggle('closing', !opening)
        animation = answer.animate(
            [
                { height: height + 'px', opacity: height ? 1 : 0 },
                { height: opening ? answer.scrollHeight + 'px' : '0px', opacity: opening ? 1 : 0 },
            ],
            { duration: 340, easing: 'cubic-bezier(.22,.75,.3,1)', fill: 'forwards' }
        )
        animation.onfinish = () => {
            item.open = opening
            animation.cancel()
            animation = null
            item.classList.remove('closing')
        }
    }
}

const svg = (content) => '<svg viewBox="0 0 400 150" aria-hidden="true">' + content + '</svg>'
const samples = [
    [
        'Monthly solar output',
        svg(
            [36, 48, 74, 89, 108, 124, 115, 98, 78, 56, 30, 22]
                .map(
                    (h, i) =>
                        `<rect x="${i * 33 + 5}" y="${132 - h}" width="22" height="${h}" rx="5" fill="${i === 5 ? orange : blue}" style="--delay:${i * 45}ms"/>`
                )
                .join('')
        ),
        'Compare data with bars, lines, areas, scatter plots, pies or donuts.',
    ],
    [
        'Damped oscillation',
        svg(
            path('M0 75H400', '#d2dae6', 1) +
                path(
                    curve((t) => 75 - 65 * Math.exp(-2 * t) * sin(8 * PI * t)),
                    blue,
                    4
                )
        ).replace('400 150', '640 150'),
        'Plot a formula and adjust its parameters with sliders.',
    ],
    [
        'Energy generated in June',
        '<strong>1,240 kWh</strong><p style="color:#15803d">↗ 14.8% from May</p>',
        'Highlight a key number and its trend next to a detailed report.',
    ],
    [
        'From sunlight to a wall outlet',
        svg(
            `<circle cx="55" cy="68" r="22" fill="#ffb331"/>` +
                path(
                    Array.from(
                        { length: 12 },
                        (_, i) =>
                            `M${55 + 30 * cos((i * PI) / 6)} ${68 + 30 * sin((i * PI) / 6)}l${10 * cos((i * PI) / 6)} ${10 * sin((i * PI) / 6)}`
                    ).join(''),
                    orange
                ) +
                path(
                    'M110 68h31l-7-7m7 7-7 7M160 90l12-48h76l-12 48zM166 66h76M197 42l-12 48m38-48-12 48m-13 0v15m-18 0h36M265 68h31l-7-7m7 7-7 7M316 67l35-30 35 30m-63-4v39h56V63M355 59l-12 17h15l-9 13',
                    blue
                )
        ),
        'Illustrate a process with a vector drawing beside the explanation.',
    ],
    [
        'How do solar panels work?',
        '<p>Solar cells convert light into <b>direct current</b>. An inverter turns it into alternating current for your home.</p><code>Power = Voltage × Current</code>',
        'Organize notes with Markdown, tables, links and code.',
    ],
    [
        'The Agentix icon',
        '<img src="assets/agentix.png" alt="Black A with a blue sphere"/>',
        'Bring images from your working folder or the web into your analysis.',
    ],
]
const formats = [...document.querySelectorAll('.formats button')]
function selectFormat(index) {
    formats.forEach((button, i) => button.setAttribute('aria-pressed', i === index))
    const [title, content, caption] = samples[index]
    $('#sample').innerHTML = '<h3>' + title + '</h3>' + content
    $('#sample')
        .querySelectorAll('path')
        .forEach((p) => p.setAttribute('pathLength', 1))
    $('#explain').textContent = caption
    if (!paused)
        $('#sample').animate(
            [
                { opacity: 0, translate: '0 14px' },
                { opacity: 1, translate: '0' },
            ],
            350
        )
}
// Map native scroll distance to the six stages. Wheel, touch and keyboard stay native.
const section = $('#features')
const panel = $('.pinned')
let selected = -1
function syncSection() {
    const distance = section.offsetHeight - panel.offsetHeight
    const position = parseFloat(getComputedStyle(panel).top) - section.getBoundingClientRect().top
    if (!distance) return
    const progress = Math.max(0, Math.min(1, position / distance))
    const index = Math.min(formats.length - 1, Math.floor(progress * formats.length))
    $('.progress').style.setProperty('--fraction', (index + 1) / formats.length)
    if (selected !== index) {
        selected = index
        selectFormat(index)
    }
}
formats.forEach(
    (button, index) =>
        (button.onclick = () => {
            const top =
                scrollY + section.getBoundingClientRect().top - parseFloat(getComputedStyle(panel).top)
            const distance = section.offsetHeight - panel.offsetHeight
            if (distance > 0)
                window.scrollTo({
                    top: top + (distance * (index + 0.5)) / formats.length,
                    behavior: 'instant',
                })
            selected = index
            selectFormat(index)
            syncSection()
        })
)
window.addEventListener('scroll', syncSection, { passive: true })
window.addEventListener('resize', syncSection)
selectFormat(0)
syncSection()

const hero = $('.hero')
hero.onpointermove = (event) => {
    if (paused || event.pointerType === 'touch') return
    const bounds = hero.getBoundingClientRect()
    hero.style.setProperty('--dx', ((event.clientX - bounds.left) / bounds.width - 0.5) * 36 + 'px')
    hero.style.setProperty('--dy', ((event.clientY - bounds.top) / bounds.height - 0.5) * 32 + 'px')
}
hero.onpointerleave = () => {
    hero.style.setProperty('--dx', '0px')
    hero.style.setProperty('--dy', '0px')
}
