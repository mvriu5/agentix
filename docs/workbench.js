// Small, self-contained previews. All edits stay in this page.
;(() => {
    const stage = $('.scene')
    const demos = [
        [
            'Globe',
            'M12 2a10 10 0 1 0 .01 0M2 12h20M12 2q-9 10 0 20 9-10 0-20',
            'Drag to rotate, or jump to a city.',
            globe,
        ],
        [
            'Spreadsheet',
            'M3 3h18v18H3zM3 9h18M10 9v12M3 15h18',
            'Edit the days or rate to recalculate the total.',
            sheet,
        ],
        ['Gantt chart', 'M3 5h9M7 12h13M14 19h8', 'Move the slider to reschedule dependent tasks.', gantt],
        [
            'Comparison',
            'M3 5h18v14H3zM12 2v20M6 12h3M15 12h3',
            'Drag the divider to compare two poster designs.',
            compare,
        ],
        ['Circuit', 'M3 6h6v4h6V6h6v12H3zM12 3v3', 'Change the resistance or open the switch.', circuit],
        [
            'Whiteboard',
            'M4 20l5-1L21 7l-4-4L5 15zM14 6l4 4',
            'Draw with your mouse or finger. Use Undo to remove a stroke.',
            sketch,
        ],
    ]
    let current = 0
    const panels = new Map()
    const buttons = demos.map(([name, icon], i) => {
        const b = document.createElement('button')
        b.innerHTML = '<svg viewBox="0 0 24 24"><path d="' + icon + '"/></svg>' + name
        b.onclick = () => openTool(i)
        $('.picker').append(b)
        return b
    })
    function openTool(i, reset = false) {
        if (i === current && !reset && stage.hasChildNodes()) return
        if (stage.hasChildNodes()) panels.set(current, Array.from(stage.children))
        current = i
        buttons.forEach((b, j) => b.setAttribute('aria-pressed', j === i))
        stage.className = 'scene ' + demos[i][3].name
        $('.hint span').textContent = demos[i][2]
        if (!reset && panels.has(i)) stage.replaceChildren(...panels.get(i))
        else demos[i][3]()
        if (!paused)
            stage.animate(
                [
                    { opacity: 0, translate: '0 8px' },
                    { opacity: 1, translate: '0 0' },
                ],
                { duration: 340 }
            )
    }
    $('.hint button').onclick = () => openTool(current, true)
    function drag(el, down, move) {
        el.onpointerdown = (e) => {
            if (e.button !== 0) return
            el.setPointerCapture(e.pointerId)
            down(e)
        }
        el.onpointermove = (e) => {
            if (el.hasPointerCapture(e.pointerId)) move(e)
        }
    }
    function globe() {
        stage.innerHTML =
            '<canvas aria-label="World globe" width="760" height="760"></canvas><div class="cities"></div>'
        const map = stage.querySelector('canvas'),
            c = map.getContext('2d')
        const cities = [
            ['London', -0.13, 51.5],
            ['Tokyo', 139.7, 35.7],
            ['Lima', -77, -12],
        ]
        const rad = PI / 180
        // Sample the land mask once, then rotate just the visible dots.
        const texture = document.createElement('canvas')
        texture.width = 720
        texture.height = 360
        const atlas = texture.getContext('2d')
        for (const ring of coastline) {
            atlas.beginPath()
            for (const [lon, lat] of ring) atlas.lineTo(360 + lon * 2, 180 - lat * 2)
            atlas.fill()
        }
        const mask = atlas.getImageData(0, 0, 720, 360).data
        const dots = []
        for (let lat = -86; lat < 88; lat += 1.55) {
            for (let lon = -180; lon < 180; lon += 1.55 / cos(lat * rad)) {
                const at = Math.floor(180 - lat * 2) * 720 + Math.floor(360 + lon * 2)
                if (mask[at * 4 + 3] > 100) dots.push([lon, lat])
            }
        }
        let yaw = 10,
            pitch = 32
        function paint() {
            const cp = cos(pitch * rad),
                sp = sin(pitch * rad)
            function project(lon, lat) {
                const a = (lon - yaw) * rad,
                    b = lat * rad,
                    z = cos(b) * cos(a)
                return [380 + 360 * cos(b) * sin(a), 380 - 360 * (sin(b) * cp - z * sp), z * cp + sin(b) * sp]
            }
            c.clearRect(0, 0, 760, 760)
            const light = c.createRadialGradient(255, 135, 20, 350, 330, 430)
            light.addColorStop(0, '#fafcff')
            light.addColorStop(0.8, '#deebff')
            light.addColorStop(1, '#93b7f4')
            c.fillStyle = light
            c.beginPath()
            c.arc(380, 380, 360, 0, tau)
            c.fill()
            c.strokeStyle = '#94b6ed88'
            c.lineWidth = 1
            function line(points) {
                let seen = false
                c.beginPath()
                for (const p of points) {
                    const [x, y, z] = project(...p)
                    if (z >= 0) {
                        if (seen) c.lineTo(x, y)
                        else c.moveTo(x, y)
                    }
                    seen = z >= 0
                }
                c.stroke()
            }
            for (let l = -180; l < 180; l += 20) line(Array.from({ length: 91 }, (_, i) => [l, i * 2 - 90]))
            for (let l = -80; l <= 80; l += 20) line(Array.from({ length: 181 }, (_, i) => [i * 2 - 180, l]))
            c.fillStyle = '#3875e6aa'
            for (const p of dots) {
                const [x, y, z] = project(...p)
                if (z > 0) c.fillRect(x - 2, y - 2, 4, 4)
            }
            c.strokeStyle = '#417de3'
            c.lineWidth = 2
            coastline.forEach(line)
            for (const [name, lon, lat] of cities) {
                const [x, y, z] = project(lon, lat)
                if (z < 0.08) continue
                c.fillStyle = '#ff8048'
                c.beginPath()
                c.arc(x, y, 10, 0, tau)
                c.fill()
                c.strokeStyle = 'white'
                c.lineWidth = 4
                c.stroke()
                c.font = '600 30px Geist'
                c.textAlign = x > 580 ? 'right' : 'left'
                const tx = x + (x > 580 ? -19 : 19)
                c.strokeText(name, tx, y + 8)
                c.fillStyle = '#153979'
                c.fillText(name, tx, y + 8)
            }
        }
        for (const [name, lon, lat] of cities) {
            const b = document.createElement('button')
            b.textContent = name
            b.onclick = () => {
                const initial = [yaw, pitch]
                const delta = ((((lon - yaw) % 360) + 540) % 360) - 180
                const startTime = performance.now()
                const frame = (now) => {
                    const t = paused ? 1 : 1 - (1 - Math.min(1, (now - startTime) / 720)) ** 3
                    yaw = initial[0] + delta * t
                    pitch = initial[1] + (lat - initial[1]) * t
                    paint()
                    if (t < 1) flight = requestAnimationFrame(frame)
                }
                cancelAnimationFrame(flight)
                flight = requestAnimationFrame(frame)
            }
            $('.cities').append(b)
        }
        let start, flight
        drag(
            map,
            (e) => {
                cancelAnimationFrame(flight)
                start = [e.clientX, e.clientY, yaw, pitch]
            },
            (e) => {
                yaw = start[2] - ((e.clientX - start[0]) * 180) / map.clientWidth
                pitch = Math.max(
                    -85,
                    Math.min(85, start[3] + ((e.clientY - start[1]) * 180) / map.clientWidth)
                )
                paint()
            }
        )
        paint()
    }
    function sheet() {
        const rows = [
            ['Design', 5, 600],
            ['Build', 9, 600],
            ['Testing', 4, 600],
            ['Launch', 1, 600],
        ]
        stage.innerHTML =
            '<div class="ledger"><code>ƒx &nbsp; =SUM(D2:D5)</code><table><thead><tr><th>Task</th><th>Days</th><th>Rate ($)</th><th>Cost</th></tr></thead><tbody>' +
            rows
                .map(
                    ([name, ...nums]) =>
                        '<tr><td>' +
                        name +
                        '</td>' +
                        nums
                            .map(
                                (n, i) =>
                                    '<td><input aria-label="' +
                                    name +
                                    (i ? ' rate' : ' days') +
                                    '" type="number" min="0" max="9999" value="' +
                                    n +
                                    '"></td>'
                            )
                            .join('') +
                        '<td></td></tr>'
                )
                .join('') +
            '</tbody><tfoot><tr><td colspan="3">Total</td><td></td></tr></tfoot></table></div>'
        function calc() {
            let sum = 0
            stage.querySelectorAll('tbody tr').forEach((row) => {
                const [days, rate] = row.querySelectorAll('input')
                const price = Number(days.value) * Number(rate.value)
                row.lastElementChild.textContent = '$' + format(price)
                sum += price
            })
            $('tfoot td:last-child').textContent = '$' + format(sum)
        }
        stage.querySelectorAll('input').forEach(
            (i) =>
                (i.oninput = () => {
                    if (+i.value < 0 || +i.value > 9999) i.value = Math.min(9999, Math.max(0, +i.value))
                    calc()
                })
        )
        calc()
    }
    function slider(label, min, max, value, update) {
        const l = document.createElement('label')
        l.innerHTML =
            label +
            '<output></output><input type="range" min="' +
            min +
            '" max="' +
            max +
            '" value="' +
            value +
            '">'
        stage.append(l)
        const input = l.lastElementChild
        input.oninput = () => (l.firstElementChild.textContent = update(+input.value))
        input.oninput()
    }
    function gantt() {
        stage.innerHTML =
            '<div class="calendar">' +
            ['Design', 'Build', 'Testing', 'Launch']
                .map((name) => '<div>' + name + '<span><b></b></span></div>')
                .join('') +
            '</div>'
        slider('Design phase', 2, 14, 5, (v) => {
            let day = 0
            stage.querySelectorAll('b').forEach((bar, i) => {
                const width = [v, 9, 4, 1][i]
                bar.style.left = (day / 28) * 100 + '%'
                bar.style.width = (width / 28) * 100 + '%'
                day += width
            })
            return v + ' days · Launch on day ' + day
        })
    }
    function compare() {
        stage.innerHTML =
            '<div class="poster"><div>Solstice<span>Design festival &nbsp; / &nbsp; June 21</span></div><div>Solstice<span>Design festival &nbsp; / &nbsp; June 21</span></div><b>↔</b><input type="range" min="0" max="100" value="50" aria-label="Design split"></div>'
        const input = $('.poster input')
        input.oninput = () => $('.poster').style.setProperty('--split', input.value + '%')
        input.oninput()
    }
    function circuit() {
        stage.innerHTML =
            '<svg viewBox="0 0 440 195"><path d="M75 85V42H180l7-10 13 20 13-20 13 20 13-20 13 20 8-10h105v53m0 40v30H75V105M54 85h42M64 105h22"/><path id="contact" d="M365 95v40"/><text x="20" y="101">5 V</text><text x="220" y="112" text-anchor="middle" id="amps"/></svg><button aria-pressed="true">Switch closed</button>'
        const toggle = stage.querySelector('button')
        let closed = true
        slider('Resistance', 100, 2000, 500, (v) => {
            $('#amps').textContent = format(closed ? 5000 / v : 0) + ' mA'
            return format(v) + ' Ω'
        })
        toggle.onclick = () => {
            closed = !closed
            toggle.setAttribute('aria-pressed', closed)
            toggle.textContent = closed ? 'Switch closed' : 'Switch open'
            $('#contact').setAttribute('d', closed ? 'M365 95v40' : 'M365 95l-25 34')
            stage.querySelector('input').oninput()
        }
    }
    function sketch() {
        stage.innerHTML =
            '<div class="pens"><button aria-pressed="true">Blue</button><button aria-pressed="false">Ink</button><button>Undo</button><button>Clear</button></div><canvas width="1200" height="580" aria-label="Drawing area"></canvas>'
        const paper = stage.querySelector('canvas'),
            pen = paper.getContext('2d'),
            [sky, ink, undo, clear] = stage.querySelectorAll('button')
        let color = blue
        const strokes = []
        function draw() {
            pen.clearRect(0, 0, 1200, 580)
            pen.lineWidth = 6
            pen.lineCap = 'round'
            pen.lineJoin = 'round'
            for (const [tint, points] of strokes) {
                pen.beginPath()
                pen.strokeStyle = tint
                for (const [x, y] of points) pen.lineTo(x, y)
                pen.stroke()
            }
        }
        function add(e) {
            const r = paper.getBoundingClientRect()
            strokes
                .at(-1)?.[1]
                .push([((e.clientX - r.left) * 1200) / r.width, ((e.clientY - r.top) * 580) / r.height])
            draw()
        }
        drag(
            paper,
            (e) => {
                strokes.push([color, []])
                add(e)
            },
            add
        )
        sky.onclick = ink.onclick = (e) => {
            color = e.target === sky ? blue : '#172131'
            for (const b of [sky, ink]) b.setAttribute('aria-pressed', b === e.target)
        }
        undo.onclick = () => {
            strokes.pop()
            draw()
        }
        clear.onclick = () => {
            strokes.length = 0
            draw()
        }
    }
    openTool(0)

    const providers = document.querySelectorAll('.provider button')
    let provider = 'Codex'
    function play() {
        document.querySelectorAll('.who').forEach((el, i) => {
            el.innerHTML =
                '<img alt="" src="assets/' + provider.toLowerCase() + '.svg">' + provider + ' ' + (i + 1)
        })
        document.querySelectorAll('.checks input').forEach((box, i) => (box.checked = i < 2))
        if (!paused)
            document.querySelectorAll('.job').forEach((job, i) => {
                job.getAnimations({ subtree: true }).forEach((a) => a.cancel())
                job.querySelectorAll('.budget,.legend,label').forEach((part, j) =>
                    part.animate(
                        [
                            { opacity: 0, translate: '0 6px' },
                            { opacity: 1, translate: '0 0' },
                        ],
                        { duration: 380, delay: 260 + i * 220 + j * 105, fill: 'backwards' }
                    )
                )
                job.animate(
                    [
                        { opacity: 0, translate: '0 16px', clipPath: 'inset(0 0 70% 0)' },
                        { opacity: 1, translate: '0 0', clipPath: 'inset(0)' },
                    ],
                    { duration: 760, delay: i * 220, fill: 'backwards', easing: 'ease-out' }
                )
            })
        $('.sr').textContent = provider + ' example generated a budget and a checklist.'
        $('#runPair').firstChild.textContent = 'Replay example '
    }
    providers.forEach(
        (b) =>
            (b.onclick = () => {
                provider = b.textContent.trim()
                providers.forEach((p) => p.setAttribute('aria-pressed', p === b))
                play()
            })
    )
    $('#runPair').onclick = play
    play()
    $('#wave').innerHTML = Array.from({ length: 28 }, (_, i) => {
        const h = 3 + Math.abs(sin(i * 0.42) * cos(i * 0.9)) * 16
        return (
            '<path style="animation-delay:-' +
            i * 0.09 +
            's" d="M' +
            (i * 5 + 2) +
            ' ' +
            (20 - h) +
            'v' +
            2 * h +
            '"/>'
        )
    }).join('')
})()
