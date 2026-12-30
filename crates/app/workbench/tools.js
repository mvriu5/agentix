"use strict"
// A bounded formula parser. Cell contents are never evaluated as JavaScript.
function calculate(cells) {
    const cache = new Map(),
        pending = new Set()
    const ref = /^[A-Z]\d{1,3}$/
    function get(key) {
        if (cache.has(key)) return cache.get(key)
        if (pending.has(key) || pending.size > 128) throw Error("Zirkelbezug")
        pending.add(key)
        try {
            let s = String(cells[key] ?? "")
            if (!s.startsWith("=")) return s.trim() !== "" && Number.isFinite(+s) ? +s : s
            const tokens =
                s
                    .slice(1)
                    .toUpperCase()
                    .replace(/\s/g, "")
                    .match(/[A-Z]+\d*|\d*\.?\d+|./g) || []
            if (tokens.length > 256) throw Error("Zu lang")
            let i = 0
            function take(t) {
                if (tokens[i++] !== t) throw Error("Syntax")
            }
            function num(k) {
                let v = +get(k)
                if (!isFinite(v)) throw Error("Wert")
                return v
            }
            function expr(min = 0) {
                let t = tokens[i++],
                    v
                if (t === "(") {
                    v = expr()
                    take(")")
                } else if (t === "-") v = -expr(3)
                else if (ref.test(t)) v = num(t)
                else if (["SUM", "AVERAGE", "MIN", "MAX", "COUNT"].includes(t)) {
                    take("(")
                    let a = tokens[i++]
                    take(":")
                    let b = tokens[i++]
                    take(")")
                    if (!ref.test(a) || !ref.test(b) || +b.slice(1) > 200) throw Error("Bereich")
                    let nums = []
                    for (let c = a.charCodeAt(0); c <= b.charCodeAt(0); c++)
                        for (let r = +a.slice(1); r <= +b.slice(1); r++) {
                            let x = get(String.fromCharCode(c) + r)
                            if (typeof x === "number") nums.push(x)
                        }
                    let sum = nums.reduce((a, b) => a + b, 0)
                    v = t === "SUM" ? sum : t === "COUNT" ? nums.length : t === "MIN" ? Math.min(...nums) : t === "MAX" ? Math.max(...nums) : sum / nums.length
                } else if (Number.isFinite(+t)) v = +t
                else throw Error("Syntax")
                while (i < tokens.length) {
                    let op = tokens[i],
                        p = { "+": 1, "-": 1, "*": 2, "/": 2, "^": 3 }[op]
                    if (!p || p < min) break
                    i++
                    let r = expr(p + (op === "^" ? 0 : 1))
                    v = op === "+" ? v + r : op === "-" ? v - r : op === "*" ? v * r : op === "/" ? v / r : v ** r
                }
                if (!Number.isFinite(v)) throw Error("Rechenfehler")
                return v
            }
            let result = expr()
            if (i !== tokens.length) throw Error("Syntax")
            cache.set(key, result)
            return result
        } finally {
            pending.delete(key)
        }
    }
    return (k) => {
        try {
            return get(k)
        } catch (e) {
            return "#" + e.message
        }
    }
}
function spreadsheet() {
    let cells = { ...(state.cells || d.cells) },
        cols = Math.min(26, Math.max(6, state.cols || d.cols || 8)),
        rows = Math.min(200, Math.max(10, state.rows || d.rows || 20))
    const key = (x, y) => String.fromCharCode(65 + x) + (y + 1)
    for (let k in cells)
        if (/^[A-Z]\d+$/.test(k)) {
            cols = Math.max(cols, k.charCodeAt(0) - 64)
            rows = Math.min(200, Math.max(rows, +k.slice(1)))
        }
    let bar = row(root),
        label = el(bar, "strong", "A1"),
        active = "A1",
        fields = {},
        formula = field(bar, cells.A1, (v) => {
            fields[active].value = v
            edit(active, v)
        })
    formula.style.flex = "1"
    formula.placeholder = "fx   =SUM(A1:A5)"
    formula.onkeydown = (e) => {
        if (e.key === "Enter") fields[active].focus()
    }
    let wrap = el(root, "section", null, "scroll")
    wrap.classList.add("sheet-view")
    let table = el(wrap, "table", null, "sheet"),
        h = el(table, "tr")
    table.style.minWidth = 44 + cols * 96 + "px"
    el(h, "th", "")
    for (let x = 0; x < cols; x++) el(h, "th", key(x, 0)[0])
    function refresh() {
        let calc = calculate(cells)
        for (let [k, f] of Object.entries(fields)) {
            if (document.activeElement === f) continue
            let v = calc(k)
            f.value = typeof v === "number" ? +v.toPrecision(12) : v
            f.style.color = String(v).startsWith("#") ? "#b64238" : String(cells[k]).startsWith("=") ? "#226bcb" : ""
        }
    }
    function edit(k, v) {
        if (v === "") delete cells[k]
        else cells[k] = v
        formula.value = v
        refresh()
        let calc = calculate(cells)
        change({
            cells,
            results: Object.fromEntries(
                Object.keys(cells)
                    .filter((k) => String(cells[k]).startsWith("="))
                    .map((k) => [k, calc(k)])
            ),
        })
    }
    for (let y = 0; y < rows; y++) {
        let r = el(table, "tr")
        el(r, "th", y + 1)
        for (let x = 0; x < cols; x++) {
            let k = key(x, y),
                f = (fields[k] = field(el(r, "td"), "", (v) => edit(k, v)))
            f.setAttribute("aria-label", k)
            f.onfocus = () => {
                wrap.querySelectorAll(".current").forEach((n) => n.classList.remove("current"))
                h.children[x + 1].classList.add("current")
                r.firstElementChild.classList.add("current")
                active = k
                label.textContent = k
                formula.value = f.value = cells[k] ?? ""
                f.select()
            }
            f.onblur = () => queueMicrotask(refresh)
            f.onkeydown = (e) => {
                if (e.key === "Enter") {
                    e.preventDefault()
                    ;(fields[key(x, y + 1)] || f).focus()
                }
            }
            f.onpaste = (e) => {
                let text = e.clipboardData.getData("text/plain")
                if (!/[\n\t]/.test(text)) return
                e.preventDefault()
                text.trimEnd()
                    .split(/\r?\n/)
                    .forEach((line, j) =>
                        line.split("\t").forEach((v, i) => {
                            if (fields[key(x + i, y + j)]) cells[key(x + i, y + j)] = v
                        })
                    )
                f.value = cells[k]
                edit(k, cells[k])
            }
        }
    }
    btn(bar, "+ Zeilen", () => {
        change({ rows: Math.min(200, rows + 10) })
        root.replaceChildren()
        spreadsheet()
    })
    btn(bar, "+ Spalte", () => {
        change({ cols: Math.min(26, cols + 1) })
        root.replaceChildren()
        spreadsheet()
    })
    btn(bar, "Im Chat", () => part("Zelle " + active + " · " + (cells[active] || "")))
    refresh()
}
function gantt() {
    const tasks = structuredClone(state.tasks || d.tasks || []),
        day = 86400000,
        stamp = (s) => Date.parse(s + "T00:00:00Z") / day,
        iso = (n) => new Date(n * day).toISOString().slice(0, 10),
        today = Math.floor(Date.now() / day)
    let bar = row(root),
        zoom = state.scale || 26,
        box = el(root, "section", null, "scroll"),
        editor = card(root),
        selected = 0
    box.classList.add("schedule")
    const storeTasks = () => change({ tasks })
    function draw() {
        box.replaceChildren()
        editor.replaceChildren()
        const base = Math.min(...tasks.map((t) => stamp(t.start)), tasks.length ? Infinity : today) - 1
        const days = Math.max(21, ...tasks.map((t) => stamp(t.start) - base + t.days + 3))
        if (!isFinite(days) || days > 5000) throw Error("Zeitraum prüfen")
        let wrap = el(box, "div")
        wrap.style.width = days * zoom + 190 + "px"
        let header = el(wrap, "div")
        header.style.cssText = "height:32px;position:sticky;top:0;background:white;z-index:3"
        for (let i = 0; i < days; i += Math.ceil(85 / zoom)) {
            let s = el(header, "small", iso(base + i).slice(5))
            s.style.cssText = "position:absolute;left:" + (190 + i * zoom) + "px"
        }
        tasks.forEach((t, i) => {
            let line = el(wrap, "div")
            line.style.cssText = "position:relative;height:48px;border-top:1px solid #e6ebf0"
            let name = btn(
                line,
                t.label,
                () => {
                    selected = i
                    draw()
                },
                i === selected ? "on" : ""
            )
            name.style.cssText = "width:178px;overflow:hidden;text-overflow:ellipsis;white-space:nowrap;position:sticky;left:0;z-index:2"
            let dep = tasks.find((x) => x.id === t.after),
                late = dep && stamp(dep.start) + dep.days > stamp(t.start)
            let b = el(line, "div", (dep ? "↳ " : "") + (t.progress || 0) + " %" + (late ? " · Konflikt" : ""))
            b.style.cssText =
                "position:absolute;top:6px;border-radius:7px;cursor:grab;height:32px;padding:5px 8px;white-space:nowrap;touch-action:none;user-select:none;background:linear-gradient(90deg,#a4cafa " +
                (t.progress || 0) +
                "%,#e0ecfc 0);color:#163d67;" +
                (late ? "outline:2px solid #c45e35" : "")
            let pos = () => {
                b.style.left = 190 + (stamp(t.start) - base) * zoom + "px"
                b.style.width = Math.max(14, t.days * zoom - 3) + "px"
                b.title = t.start + " · " + t.days + " Tage"
            }
            pos()
            let handle = el(b, "span", "⋮")
            handle.style.cssText = "position:absolute;right:2px;cursor:ew-resize;padding:0 3px"
            b.onpointerdown = (e) => {
                b.setPointerCapture(e.pointerId)
                selected = i
                let start = stamp(t.start),
                    days = t.days,
                    resize = e.target === handle
                b.onpointermove = (m) => {
                    let n = Math.round((m.clientX - e.clientX) / zoom)
                    if (resize) t.days = Math.max(1, days + n)
                    else t.start = iso(start + n)
                    pos()
                }
            }
            b.onpointerup = b.onpointercancel = () => {
                b.onpointermove = null
                storeTasks()
                draw()
            }
        })
        let t = tasks[selected]
        if (!t) return el(editor, "p", "Lege die erste Aufgabe an.")
        let r = row(editor)
        field(r, t.label, (v) => {
            t.label = v
            storeTasks()
        }).onchange = draw
        let set = (key, v) => {
            t[key] = v
            storeTasks()
            draw()
        }
        field(r, t.start, () => {}, "date").onchange = (e) => {
            if (e.target.value) set("start", e.target.value)
        }
        el(r, "small", "Tage")
        field(r, t.days, () => {}, "number").onchange = (e) => set("days", Math.max(1, Math.min(3650, Math.round(+e.target.value))))
        el(r, "small", "Fortschritt")
        range(r, t.progress || 0, 0, 100, 5, () => {}).onchange = (e) => set("progress", +e.target.value)
        select(r, [{ label: "Kein Vorgänger", value: "" }, ...tasks.filter((x) => x !== t).map((x) => ({ label: x.label, value: x.id }))], t.after || "", (v) =>
            set("after", v)
        )
        btn(r, "Entfernen", () => {
            tasks.splice(selected, 1)
            tasks.forEach((x) => {
                if (x.after === t.id) delete x.after
            })
            selected = 0
            storeTasks()
            draw()
        })
    }
    btn(
        bar,
        "+ Aufgabe",
        () => {
            tasks.push({
                id: String(Date.now()),
                label: "Aufgabe " + (tasks.length + 1),
                start: iso(tasks.length ? stamp(tasks.at(-1).start) + tasks.at(-1).days : today),
                days: 4,
            })
            selected = tasks.length - 1
            storeTasks()
            draw()
        },
        "primary"
    )
    btn(bar, "Abhängigkeiten planen", () => {
        let starts = new Map(),
            seen = new Set()
        function visit(t) {
            if (starts.has(t)) return starts.get(t)
            if (seen.has(t)) throw Error()
            seen.add(t)
            let dep = tasks.find((x) => x.id === t.after)
            let s = Math.max(stamp(t.start), dep ? visit(dep) + dep.days : -Infinity)
            starts.set(t, s)
            return s
        }
        try {
            tasks.forEach(visit)
            starts.forEach((s, t) => (t.start = iso(s)))
            storeTasks()
            draw()
        } catch {
            toast("Zyklische Abhängigkeit")
        }
    })
    range(bar, zoom, 8, 56, 1, (v) => {
        zoom = v
        change({ scale: v })
        draw()
    })
    draw()
}

function stage() {
    let canvas = el(el(root, "div", null, "drawing"), "canvas", null, "stage")
    canvas.width = 1440
    canvas.height = 840
    canvas.style.cssText = "width:100%;height:auto;touch-action:none;cursor:crosshair;background:white;border-radius:16px"
    let xy = (e) => {
        let b = canvas.getBoundingClientRect()
        return [Math.round(((e.clientX - b.left) * 1440) / b.width), Math.round(((e.clientY - b.top) * 840) / b.height)]
    }
    return { canvas, ctx: canvas.getContext("2d"), xy }
}
function whiteboard() {
    let bar = row(root),
        tool = "Stift",
        color = "#20344b",
        width = 4,
        lines = structuredClone(state.strokes || d.strokes || []),
        redo = [],
        stroke
    let { canvas, ctx, xy } = stage()
    function draw() {
        ctx.clearRect(0, 0, 1440, 840)
        ctx.lineJoin = ctx.lineCap = "round"
        for (let s of lines) {
            let [x, y] = s.points[0],
                [a, b] = s.points.at(-1)
            ctx.lineWidth = s.width || 4
            ctx.strokeStyle = s.color || "#20344b"
            ctx.globalCompositeOperation = s.tool === "Radierer" ? "destination-out" : "source-over"
            ctx.beginPath()
            ctx.moveTo(x, y)
            if (s.tool === "Box") ctx.rect(x, y, a - x, b - y)
            else if (s.tool === "Kreis") ctx.ellipse((x + a) / 2, (y + b) / 2, Math.abs(a - x) / 2, Math.abs(b - y) / 2, 0, 0, 7)
            else if (s.tool === "Pfeil") {
                let t = Math.atan2(b - y, a - x)
                ctx.lineTo(a, b)
                for (let z of [-0.5, 0.5]) {
                    ctx.moveTo(a, b)
                    ctx.lineTo(a - 22 * Math.cos(t + z), b - 22 * Math.sin(t + z))
                }
            } else {
                ctx.lineTo(x + 0.1, y)
                for (let p of s.points) ctx.lineTo(...p)
            }
            ctx.stroke()
        }
    }
    let persist = () => {
        change({ strokes: lines })
        draw()
    }
    for (let mode of ["Stift", "Radierer", "Box", "Kreis", "Pfeil"])
        btn(
            bar,
            mode,
            (e) => {
                tool = mode
                bar.querySelector(".on")?.classList.remove("on")
                e.target.classList.add("on")
            },
            mode === tool ? "on" : ""
        )
    field(bar, color, (v) => (color = v), "color")
    range(bar, width, 1, 24, 1, (v) => (width = v))
    btn(bar, "↶", () => {
        if (lines.length) {
            redo.push(lines.pop())
            persist()
        }
    })
    btn(bar, "↷", () => {
        if (redo.length) {
            lines.push(redo.pop())
            persist()
        }
    })
    btn(bar, "Im Chat", () => part("Whiteboard · Zeichnung unter state.strokes, Koordinaten 1440 × 840"))
    canvas.onpointerdown = (e) => {
        if (JSON.stringify(lines).length > 840000) return toast("Zeichenfläche voll")
        canvas.setPointerCapture(e.pointerId)
        redo = []
        stroke = { tool, color, width: tool === "Radierer" ? width * 5 : width, points: [xy(e)] }
        lines.push(stroke)
        draw()
    }
    canvas.onpointermove = (e) => {
        if (!stroke) return
        let p = xy(e),
            pts = stroke.points
        if (["Stift", "Radierer"].includes(tool)) {
            if (pts.length < 3500 && Math.hypot(p[0] - pts.at(-1)[0], p[1] - pts.at(-1)[1]) > 2) pts.push(p)
        } else pts[1] = p
        draw()
    }
    canvas.onpointerup = canvas.onpointercancel = () => {
        stroke = null
        persist()
    }
    draw()
}
async function comparison() {
    let bar = row(root),
        box = card(root),
        wrap = el(box, "div")
    box.classList.add("compare-view")
    wrap.style.cssText =
        "position:relative;height:calc(var(--vh,1vh) * 64);overflow:hidden;border-radius:12px;touch-action:none;cursor:ew-resize;background:#eef2f6"
    let sources = d.items || [],
        layers = []
    for (let i = 0; i < 2; i++) {
        let item = sources[i] || {},
            layer = el(wrap, "div")
        layers.push(layer)
        layer.style.cssText = "position:absolute;inset:0;pointer-events:none"
        let src = d.files?.[i] ? URL.createObjectURL(new Blob([await bytes(i)])) : item.src
        if (/^https:\/\//.test(src) || src?.startsWith("blob:")) {
            let img = el(layer, "img")
            img.src = src
            img.style.cssText = "width:100%;height:100%;object-fit:contain;display:block;background:white"
        } else if (item.html) {
            let frame = el(layer, "iframe")
            frame.sandbox = ""
            frame.srcdoc = clean(item.html, true)
            frame.style.cssText = "width:100%;height:100%;background:white"
        } else el(layer, "h1", "Zwei Bilder in der Galerie auswählen")
        let label = el(wrap, "strong", item.label || (i ? "Nachher" : "Vorher"))
        label.style.cssText =
            "position:absolute;z-index:2;top:15px;" + (i ? "right" : "left") + ":14px;background:white;padding:6px 12px;border-radius:8px;pointer-events:none"
    }
    let line = el(wrap, "div")
    line.style.cssText = "position:absolute;top:0;bottom:0;width:3px;background:#286dc9;pointer-events:none"
    let knob = el(line, "div", "↔")
    knob.style.cssText =
        "position:absolute;top:48%;left:-18px;border-radius:50%;background:#286dc9;color:white;font-size:22px;text-align:center;width:39px;height:39px"
    let pos = state.split ?? 50,
        vertical = !!state.vertical
    let slider = range(bar, pos, 0, 100, 1, set)
    function show() {
        layers[1].style.clipPath = vertical ? "inset(" + pos + "% 0 0 0)" : "inset(0 0 0 " + pos + "%)"
        Object.assign(line.style, {
            left: vertical ? "0" : pos + "%",
            top: vertical ? pos + "%" : "0",
            width: vertical ? "100%" : "3px",
            height: vertical ? "3px" : "100%",
        })
        knob.style.left = vertical ? "48%" : "-18px"
        knob.style.top = vertical ? "-18px" : "48%"
        wrap.style.cursor = vertical ? "ns-resize" : "ew-resize"
        slider.value = pos
    }
    function set(v) {
        pos = v
        show()
        change({ split: v, vertical })
    }
    btn(bar, "Richtung wechseln", () => {
        vertical = !vertical
        set(pos)
    })
    btn(bar, "Zentrieren", () => set(50))
    function move(e) {
        let b = wrap.getBoundingClientRect()
        set(Math.round(Math.min(1, Math.max(0, vertical ? (e.clientY - b.top) / b.height : (e.clientX - b.left) / b.width)) * 100))
    }
    wrap.onpointerdown = (e) => {
        wrap.setPointerCapture(e.pointerId)
        move(e)
    }
    wrap.onpointermove = (e) => {
        if (wrap.hasPointerCapture(e.pointerId)) move(e)
    }
    show()
}
async function globe() {
    const land = await (await fetch("/land.json")).json(),
        bar = row(root),
        { canvas, ctx, xy } = stage(),
        details = card(root)
    const rad = Math.PI / 180,
        points = d.markers || [],
        unit = (lat, lon) => [Math.cos(lat * rad) * Math.sin(lon * rad), Math.sin(lat * rad), Math.cos(lat * rad) * Math.cos(lon * rad)]
    const paths = land.flat().map((ring) => ring.map(([lon, lat]) => unit(lat, lon)))
    let yaw = state.lon ?? 10,
        pitch = state.lat ?? 25,
        zoom = state.zoom ?? 1,
        drag,
        visible = [],
        auto = false
    function draw() {
        ctx.clearRect(0, 0, 1440, 840)
        let r = 380 * zoom,
            sy = Math.sin(yaw * rad),
            cy = Math.cos(yaw * rad),
            sp = Math.sin(pitch * rad),
            cp = Math.cos(pitch * rad)
        function project([x, y, z]) {
            let depth = x * sy + z * cy
            return [720 + r * (x * cy - z * sy), 420 - r * (y * cp - depth * sp), y * sp + depth * cp]
        }
        ctx.save()
        ctx.beginPath()
        ctx.arc(720, 420, r, 0, 7)
        ctx.clip()
        let g = ctx.createRadialGradient(550, 250, 10, 720, 420, r)
        g.addColorStop(0, "#f1f8ff")
        g.addColorStop(1, "#bad5f0")
        ctx.fillStyle = g
        ctx.fillRect(0, 0, 1440, 840)
        function path(coords) {
            ctx.beginPath()
            let last = false
            for (let p of coords) {
                let [x, y, z] = project(p)
                if (z >= 0) {
                    if (last) ctx.lineTo(x, y)
                    else ctx.moveTo(x, y)
                }
                last = z >= 0
            }
            ctx.stroke()
        }
        ctx.lineWidth = 1
        ctx.strokeStyle = "#ffffff98"
        for (let lat = -75; lat <= 75; lat += 15) path(Array.from({ length: 181 }, (_, i) => unit(lat, 2 * i)))
        for (let lon = 0; lon < 360; lon += 15) path(Array.from({ length: 91 }, (_, i) => unit(i * 2 - 90, lon)))
        ctx.lineWidth = 1.8
        ctx.strokeStyle = "#497994"
        paths.forEach(path)
        let pts = points.map((m) => unit(m.lat, m.lon))
        ctx.strokeStyle = "#316db6"
        ctx.lineWidth = 3
        if (d.route !== false)
            for (let i = 1; i < pts.length; i++)
                path(
                    Array.from({ length: 81 }, (_, j) => {
                        let p = pts[i].map((x, k) => x * j + pts[i - 1][k] * (80 - j))
                        return p.map((v) => v / Math.hypot(...p))
                    })
                )
        ctx.restore()
        visible = []
        pts.forEach((v, i) => {
            let [x, y, z] = project(v)
            if (z < 0) return
            visible.push([x, y, i])
            ctx.beginPath()
            ctx.arc(x, y, d.selected === i ? 12 : 8, 0, 7)
            ctx.fillStyle = "#1757af"
            ctx.fill()
            ctx.strokeStyle = "white"
            ctx.stroke()
            ctx.fillStyle = "#123454"
            ctx.font = "bold 20px system-ui"
            ctx.fillText(points[i].label, x + 15, y + 6)
        })
    }
    let persist = () => change({ lon: yaw, lat: pitch, zoom })
    function focus(i) {
        let p = points[i]
        yaw = p.lon
        pitch = p.lat
        save({ selected: i })
        details.replaceChildren()
        el(details, "strong", p.label)
        el(details, "p", p.detail || p.lat + "°, " + p.lon + "°")
        persist()
        draw()
    }
    if (points.length)
        select(
            bar,
            points.map((p, i) => ({ label: p.label, value: i })),
            d.selected || 0,
            (v) => focus(+v)
        )
    range(bar, zoom, 0.6, 3, 0.05, (v) => {
        zoom = v
        persist()
        draw()
    })
    function animate() {
        if (auto && canvas.isConnected) {
            yaw += 0.18
            draw()
            requestAnimationFrame(animate)
        }
    }
    btn(bar, "Rotation", (e) => {
        auto = !auto
        e.target.classList.toggle("on", auto)
        if (auto) animate()
        else persist()
    })
    canvas.onpointerdown = (e) => {
        canvas.setPointerCapture(e.pointerId)
        drag = [...xy(e), yaw, pitch]
    }
    canvas.onpointermove = (e) => {
        if (!drag) return
        let [x, y] = xy(e)
        yaw = drag[2] - ((x - drag[0]) * 0.18) / zoom
        pitch = Math.max(-90, Math.min(90, drag[3] + ((y - drag[1]) * 0.18) / zoom))
        draw()
    }
    canvas.onpointerup = canvas.onpointercancel = (e) => {
        let [x, y] = xy(e)
        drag = null
        let hit = visible.find(([a, b]) => Math.hypot(a - x, b - y) < 24)
        if (hit) focus(hit[2])
        else persist()
    }
    el(details, "small", "Ziehen zum Drehen · Ort anklicken · Natural Earth")
    draw()
}

// Modified nodal analysis for ideal DC sources and linear resistors.
function solveDC(parts, wires) {
    if (!parts.length || parts.length > 80) throw Error("1 bis 80 Bauteile")
    let parent = new Map()
    function find(x) {
        let y = parent.get(x)
        if (y == null || y === x) return x
        let r = find(y)
        parent.set(x, r)
        return r
    }
    for (let [a, b] of wires) parent.set(find(a), find(b))
    let sources = parts.filter((p) => p.kind === "source")
    if (!sources.length) throw Error("Spannungsquelle fehlt")
    let ground = find(sources[0].id + ":1"),
        nodes = new Map([[ground, -1]])
    function idx(p, i) {
        let key = find(p.id + ":" + i)
        if (!nodes.has(key)) nodes.set(key, nodes.size - 1)
        return nodes.get(key)
    }
    let links = parts.map((p) => [idx(p, 0), idx(p, 1)])
    let n = nodes.size - 1,
        m = n + sources.length,
        A = Array.from({ length: m }, () => new Float64Array(m + 1))
    function add(i, j, x) {
        if (i >= 0 && j >= 0) A[i][j] += x
    }
    parts.forEach((p, i) => {
        let [a, b] = links[i]
        if (p.kind === "source") {
            let z = n + sources.indexOf(p)
            add(z, a, 1)
            add(z, b, -1)
            add(a, z, 1)
            add(b, z, -1)
            A[z][m] = +p.value
        } else {
            let g = p.kind === "switch" ? (p.closed ? 1e5 : 0) : 1 / Math.max(0.00001, +p.value)
            add(a, a, g)
            add(b, b, g)
            add(a, b, -g)
            add(b, a, -g)
        }
    })
    for (let i = 0; i < m; i++) {
        let pivot = i
        for (let j = i + 1; j < m; j++) if (Math.abs(A[j][i]) > Math.abs(A[pivot][i])) pivot = j
        if (Math.abs(A[pivot][i]) < 1e-12) throw Error("Verdrahtung prüfen · schwebender Knoten oder widersprüchliche Quellen")
        let tmp = A[i]
        A[i] = A[pivot]
        A[pivot] = tmp
        let div = A[i][i]
        for (let j = i; j <= m; j++) A[i][j] /= div
        for (let k = 0; k < m; k++)
            if (k !== i) {
                let f = A[k][i]
                for (let j = i; j <= m; j++) A[k][j] -= f * A[i][j]
            }
    }
    return parts.map((p, i) => {
        let [a, b] = links[i],
            voltage = (A[a]?.[m] || 0) - (A[b]?.[m] || 0)
        let current =
            p.kind === "source" ? A[n + sources.indexOf(p)][m] : p.kind === "switch" ? (p.closed ? voltage * 1e5 : 0) : voltage / Math.max(0.00001, +p.value)
        return { voltage, current }
    })
}
function circuit() {
    let parts = structuredClone(
        state.parts ??
            d.parts ?? [
                { id: "V1", kind: "source", value: 5, x: 300, y: 200 },
                { id: "R1", kind: "resistor", value: 1000, x: 900, y: 480 },
            ]
    )
    let wires = structuredClone(
        state.wires ??
            d.wires ??
            (d.parts
                ? []
                : [
                      ["V1:0", "R1:0"],
                      ["V1:1", "R1:1"],
                  ])
    )
    let bar = row(root),
        { canvas, ctx, xy } = stage(),
        controls = card(root),
        output = row(controls),
        edit = row(controls),
        selected = 0,
        start,
        drag,
        mouse,
        ports = new Map()
    const write = () => change({ parts, wires })
    const line = (...points) => {
        ctx.beginPath()
        for (let p of points) ctx.lineTo(...p)
        ctx.stroke()
    }
    function draw() {
        ctx.clearRect(0, 0, 1440, 840)
        ctx.lineWidth = 3
        ctx.fillStyle = "#d2ddeb"
        for (let i = 0; i < 1440; i += 20) for (let j = 0; j < 840; j += 20) ctx.fillRect(i, j, 2, 2)
        ctx.font = "22px system-ui"
        ctx.textAlign = "center"
        ports.clear()
        output.replaceChildren()
        let result = []
        try {
            result = solveDC(parts, wires)
            let p = result[selected]
            if (p)
                el(
                    output,
                    "strong",
                    parts[selected].id +
                        " · " +
                        p.voltage.toFixed(3) +
                        " V · " +
                        (1000 * p.current).toFixed(3) +
                        " mA · " +
                        (1000 * p.voltage * p.current).toFixed(2) +
                        " mW"
                )
        } catch (e) {
            el(output, "strong", e.message)
        }
        el(output, "small", start ? "Zweiten Anschluss wählen" : "Gleichstrom · Zwei Anschlüsse anklicken · Verbindung erneut wählen zum Trennen")
        parts.forEach(({ x, y, id }) => {
            ports.set(id + ":0", [x - 110, y])
            ports.set(id + ":1", [x + 110, y])
        })
        ctx.strokeStyle = "#4a7ba6"
        for (let [a, b] of wires) {
            let p = ports.get(a),
                q = ports.get(b)
            if (!p || !q) continue
            let mid = (p[1] + q[1]) / 2
            line(p, [p[0], mid], [q[0], mid], q)
        }
        if (start && mouse && ports.has(start)) line(ports.get(start), mouse)
        parts.forEach((p, i) => {
            let { x, y, id, kind, value } = p
            ctx.strokeStyle = i === selected ? "#286ac2" : "#344960"
            ctx.fillStyle = "#fff"
            ctx.fillRect(x - 65, y - 32, 130, 64)
            line([x - 110, y], [x - 65, y])
            line([x + 65, y], [x + 110, y])
            if (kind === "source") {
                ctx.beginPath()
                ctx.arc(x, y, 36, 0, 7)
                ctx.fill()
                ctx.stroke()
                line([x - 65, y], [x - 36, y])
                line([x + 36, y], [x + 65, y])
                ctx.fillStyle = "#285b90"
                ctx.fillText("+  −", x, y + 7)
            } else if (kind === "switch") line([x - 65, y], [x + 65, y - (p.closed ? 0 : 38)])
            else ctx.strokeRect(x - 65, y - 26, 130, 52)
            ctx.fillStyle = "#20344b"
            ctx.fillText(id + " · " + (kind === "switch" ? (p.closed ? "Ein" : "Aus") : value + (kind === "source" ? " V" : " Ω")), x, y - 54)
            if (result[i]) ctx.fillText((result[i].current * 1000).toFixed(2) + " mA", x, y + 65)
            for (let k of [0, 1]) {
                let key = id + ":" + k
                ctx.fillStyle = key === start ? "#ef934b" : "#276fba"
                ctx.beginPath()
                ctx.arc(...ports.get(key), 11, 0, 7)
                ctx.fill()
            }
        })
    }
    function editor() {
        edit.replaceChildren()
        let p = parts[selected]
        if (!p) return
        if (p.kind === "switch")
            btn(edit, "Schalten", () => {
                p.closed = !p.closed
                write()
                draw()
            })
        else {
            el(edit, "small", p.kind === "source" ? "Volt" : "Ohm")
            field(
                edit,
                p.value,
                (v) => {
                    p.value = p.kind === "source" ? v : Math.max(0.001, v)
                    write()
                    draw()
                },
                "number"
            )
        }
        btn(edit, "Bauteil entfernen", () => {
            wires = wires.filter((pair) => pair.every((k) => !k.startsWith(p.id + ":")))
            parts.splice(selected, 1)
            start = null
            selected = 0
            write()
            editor()
            draw()
        })
        btn(edit, "Im Chat", () => part("Schaltung · " + p.id + " " + output.innerText))
    }
    for (let [kind, label, prefix] of [
        ["source", "+ Quelle", "V"],
        ["resistor", "+ Widerstand", "R"],
        ["switch", "+ Schalter", "S"],
    ])
        btn(bar, label, () => {
            if (parts.length >= 80) return
            let n = 1
            while (parts.some((p) => p.id === prefix + n)) n++
            selected = parts.length
            parts.push({
                id: prefix + n,
                kind,
                value: kind === "source" ? 5 : 1000,
                x: 180 + (selected % 4) * 340,
                y: 120 + (Math.floor(selected / 4) % 4) * 180,
            })
            write()
            editor()
            draw()
        })
    btn(bar, "Letztes Kabel lösen", () => {
        wires.pop()
        start = null
        write()
        draw()
    })
    canvas.onpointerdown = (e) => {
        let [x, y] = xy(e)
        let port = [...ports].find(([, p]) => Math.hypot(p[0] - x, p[1] - y) < 24)?.[0]
        if (port) {
            if (start) {
                if (port !== start) {
                    let i = wires.findIndex((pair) => pair.includes(start) && pair.includes(port))
                    if (i < 0) wires.push([start, port])
                    else wires.splice(i, 1)
                    write()
                }
                start = null
            } else start = port
            draw()
            return
        }
        start = null
        let i = parts.findLastIndex((p) => Math.abs(p.x - x) < 90 && Math.abs(p.y - y) < 65)
        if (i >= 0) {
            selected = i
            drag = [x - parts[i].x, y - parts[i].y]
            canvas.setPointerCapture(e.pointerId)
            editor()
        }
        draw()
    }
    canvas.onpointermove = (e) => {
        mouse = xy(e)
        if (drag) {
            let p = parts[selected]
            p.x = Math.max(120, Math.min(1320, Math.round((mouse[0] - drag[0]) / 20) * 20))
            p.y = Math.max(80, Math.min(760, Math.round((mouse[1] - drag[1]) / 20) * 20))
        }
        if (start || drag) draw()
    }
    canvas.onpointerup = canvas.onpointercancel = () => {
        if (drag) write()
        drag = null
    }
    draw()
    editor()
}
function settings() {
    const book = d.book,
        current = book.profiles[book.active],
        welcome = d.tab === "Willkommen",
        pages = ["Profil", "Integrationen", "Nutzung"]
    let tab = pages.includes(d.tab) ? d.tab : "Profil",
        accounts,
        loading = false,
        refreshTimer,
        nextRefresh = 0
    root.classList.add("settings")
    const tabs = welcome ? null : el(root, "nav", null, "settings-tabs")
    const panel = el(root, "div")
    if (tabs) {
        tabs.setAttribute("aria-label", "Einstellungen")
        for (const name of pages)
            btn(tabs, name, () => {
                if (tab === name) return
                tab = name
                scheduleUsage()
                draw()
                window.scrollTo(0, 0)
            })
    }
    function draw() {
        panel.replaceChildren()
        if (tabs) {
            tabs.style.setProperty("--index", pages.indexOf(tab))
            for (const button of tabs.children)
                button.setAttribute("aria-pressed", String(button.textContent === tab))
        }
        if (tab === "Nutzung") usage()
        else if (tab === "Integrationen") integrations()
        else profile()
    }
    function profile() {
        const c = card(panel)
        const line = row(c)
        line.classList.add("profile-head")
        const avatar = el(line, "span", null, "avatar")
        avatar.setAttribute("aria-hidden", "true")
        const info = el(line, "div", null, "identity")
        el(info, "strong", welcome ? "Wie möchtest du heißen?" : current.name)
        el(info, "small", "Lokales Profil")
        const label = el(c, "label", "Anzeigename")
        const name = field(label, current.name, preview)
        name.maxLength = 60
        name.placeholder = "Dein Name"
        const actions = row(c)
        el(actions, "small", welcome ? "Du kannst den Namen jederzeit ändern." : "Auf diesem Gerät gespeichert.")
        const save = btn(actions, welcome ? "Loslegen" : "Speichern", () => {
            current.name = name.value.trim()
            send({ book, welcome })
            if (!welcome) {
                draw()
                toast("Anzeigename gespeichert")
            }
        }, "primary")
        function preview() {
            const value = name.value.trim()
            avatar.textContent = value.split(/\s+/).slice(0, 2).map(s => Array.from(s)[0]).join("").toUpperCase() || "?"
            save.disabled = !value || (!welcome && value === current.name)
        }
        preview()
        name.onkeydown = e => {
            if (e.key === "Enter" && !e.isComposing) save.click()
        }
        if (welcome) {
            name.focus()
            name.select()
        } else {
            const appearance = card(panel)
            el(appearance, "h2", "Darstellung")
            const choices = el(appearance, "div", null, "theme-options")
            const setTheme = dark => {
                document.documentElement.classList.toggle("dark", dark)
                for (const [i, option] of Array.from(choices.children).entries())
                    option.setAttribute("aria-pressed", String(Boolean(i) === dark))
            }
            for (const dark of [false, true]) {
                const option = btn(choices, "", () => {
                    d.dark = dark
                    setTheme(dark)
                    send({ dark })
                })
                el(option, "span", null, dark ? "sample night" : "sample")
                el(option, "span", dark ? "Dunkel" : "Hell")
            }
            setTheme(Boolean(d.dark))
        }
    }
    function scheduleUsage() {
        clearTimeout(refreshTimer)
        if (tab !== "Nutzung" || document.hidden || loading || !panel.isConnected) return
        if (Date.now() >= nextRefresh) refreshAccounts(Boolean(accounts))
        else refreshTimer = setTimeout(scheduleUsage, nextRefresh - Date.now())
    }
    if (!welcome) document.addEventListener("visibilitychange", scheduleUsage)
    window.showAccounts = (values) => {
        loading = false
        accounts = [...values, ...(accounts || []).filter(old => !values.some(a => a.provider === old.provider))]
        nextRefresh = Date.now() + 5 * 60 * 1000
        scheduleUsage()
        if (tab === "Nutzung") draw()
    }
    function refreshAccounts(claudeOnly = false) {
        if (loading) return
        clearTimeout(refreshTimer)
        loading = true
        send({ accounts: true, claudeOnly })
    }
    function usage() {
        if (!accounts) refreshAccounts()
        const bar = row(panel)
        bar.classList.add("spread")
        el(bar, "h2", "Nutzung & Limits")
        btn(bar, loading ? "Wird geladen …" : "Aktualisieren", () => {
            refreshAccounts()
            draw()
        }).disabled = loading
        for (const provider of ["Claude", "Codex"]) {
            const a = accounts?.find((item) => item.provider === provider)
            const claude = provider === "Claude"
            const box = card(panel)
            box.className = claude ? "account claude" : "account codex"
            const heading = row(box)
            el(heading, "span", null, "provider-mark")
            const identity = el(heading, "div", null, "identity")
            el(identity, "strong", provider)
            el(identity, "small", a?.error || a?.email || (a ? "Konto verbunden" : "Konto wird geprüft …"))
            if (a?.plan) el(heading, "span", a.plan, "plan")
            const windows = (a?.windows || []).filter(w => !w.reset || w.reset * 1000 > Date.now())
            const limits = claude ? [300, 10080].map(minutes => windows.find(w => w.minutes === minutes) || { minutes }) : windows
            for (const w of limits) {
                const meter = el(box, "div", null, "meter")
                const ring = el(meter, "span", "–", "ring")
                ring.setAttribute("aria-hidden", "true")
                const detail = el(meter, "div")
                const duration = w.minutes === 10080 ? "7 Tage" : !w.minutes ? "Limit" : w.minutes % 60 ? w.minutes + " Min." : w.minutes / 60 + " Stunden"
                el(detail, "strong", duration)
                if (w.blocked || w.percent >= 90) meter.classList.add("warning")
                if (Number.isFinite(w.percent)) {
                    const value = Math.min(100, Math.max(0, w.percent))
                    ring.textContent = Math.round(value) + "%"
                    ring.style.setProperty("--usage", value + "%")
                    const track = el(detail, "progress")
                    track.max = 100
                    track.value = value
                    track.setAttribute("aria-label", provider + " · " + duration + " genutzt")
                }
                el(detail, "span", w.blocked ? "Limit erreicht" : Number.isFinite(w.percent) ? "genutzt" : !a ? "Wird geprüft …" : "Noch keine aktuellen Daten")
                if (w.reset) el(detail, "small", "Reset am " + new Date(w.reset * 1000).toLocaleString("de-DE", { dateStyle: "medium", timeStyle: "short" }))
                if (w.observed) el(detail, "small", "Stand " + new Date(w.observed * 1000).toLocaleString("de-DE", { day: "2-digit", month: "2-digit", hour: "2-digit", minute: "2-digit" }))
            }
            if (claude) {
                if (a && !a.error) {
                    if (limits.some(w => w.cached)) el(box, "p", "Live-Abfrage nicht verfügbar. Angezeigt wird der letzte gespeicherte Stand.")
                    el(box, "small", "Automatische Aktualisierung alle 5 Minuten.")
                }
                if (a?.tokens != null) el(box, "small", a.tokens.toLocaleString("de-DE") + " Token seit dem Start von Agentix, inkl. Cache")
                btn(box, "Bei Claude prüfen ↗", () => send({ openClaudeUsage: true }), "usage-link")
            } else if (a && !a.error && !windows.length) el(box, "p", "Codex hat noch keine Verbrauchsdaten gemeldet.")
        }
    }
    function integrations() {
        const github = "https://api.github.com/repos/"
        const metrics = [
            { label: "Sterne", value: "/stargazers_count" },
            { label: "Forks", value: "/forks_count" },
            { label: "Offene Issues und Pull Requests", value: "/open_issues_count" },
        ]
        function edit(index, repo) {
            const old = current.links[index]
            panel.replaceChildren()
            const c = card(panel)
            el(c, "h2", repo ? "GitHub-Repository" : "JSON über HTTPS")
            const url = field(el(c, "label", repo ? "Repository" : "Öffentliche URL"), repo ? old?.url.slice(github.length) : old?.url, () => {})
            url.placeholder = repo ? "owner/repository" : "https://example.org/data.json"
            const label = el(c, "label", repo ? "Kennzahl" : "JSON-Pfad")
            const path = repo ? select(label, metrics, old?.path ?? metrics[0].value, () => {}) : field(label, old?.path, () => {})
            if (!repo) path.placeholder = "/data/value"
            const name = field(el(c, "label", repo ? "Name (optional)" : "Name"), old?.name, () => {})
            name.maxLength = 80
            if (repo) name.placeholder = "Repository und Kennzahl"
            const interval = field(el(c, "label", "Aktualisierung in Sekunden"), old?.interval ?? (repo ? 300 : 60), () => {}, "number")
            Object.assign(interval, { min: 15, max: 3600, required: true })
            el(c, "p", "Nur öffentliche Daten ohne Zugangsdaten. Quelle und Wert werden Teil des Canvas.")
            const actions = row(c)
            btn(actions, "Speichern", () => {
                const source = repo ? url.value.trim().replace(/^https:\/\/github\.com\//i, "").replace(/\/$/, "") : url.value.trim()
                if (repo && !/^[\w-]+\/(?!\.{1,2}$)[\w.-]+$/.test(source)) return toast("Repository als owner/repository eingeben")
                let u
                try {
                    u = new URL(repo ? github + source : source)
                } catch {
                    return toast("URL prüfen")
                }
                if (u.protocol !== "https:" || u.username || u.password || /[?#]/.test(u.href) || u.href.length > 2048)
                    return toast("Öffentliche HTTPS-URL ohne Parameter eingeben")
                if (!repo && !name.value.trim()) return toast("Name eingeben")
                if (path.value && !path.value.startsWith("/")) return toast("JSON-Pfad mit / beginnen")
                if (!interval.reportValidity()) return
                const item = {
                    name: name.value.trim() || (source.split("/")[1] + " · " + path.selectedOptions[0].textContent).slice(0, 80),
                    path: path.value,
                    url: u.href,
                    interval: +interval.value,
                }
                if (old) current.links[index] = item
                else current.links.push(item)
                send({ book })
                draw()
            }, "primary")
            btn(actions, "Abbrechen", draw)
            window.scrollTo(0, 0)
            url.focus()
        }
        if (current.links.length < 40) {
            const c = card(panel)
            el(c, "h2", "Live-Daten verbinden")
            el(c, "p", "Verfolge Sterne, Forks oder offene Issues auf deinem Canvas. Für andere Quellen kannst du einen JSON-Pfad angeben.")
            const actions = row(c)
            btn(actions, "+ GitHub", () => edit(-1, true), "primary")
            btn(actions, "+ HTTPS · JSON", () => edit(-1, false))
        }
        current.links.forEach((v, i) => {
            const item = card(panel)
            const repo = v.url.startsWith(github) && metrics.some(m => m.value === v.path) && v.url.slice(github.length).split("/").length === 2
            el(item, "small", (repo ? "GitHub" : "HTTPS · JSON") + " · alle " + v.interval + " s")
            el(item, "h2", v.name)
            el(item, "p", (repo ? v.url.slice(github.length) : v.url) + (v.path ? " · " + v.path : ""))
            const actions = row(item)
            btn(actions, "Auf Canvas", () => send({ connect: i }), "primary")
            btn(actions, "Bearbeiten", () => edit(i, repo))
            btn(actions, "Entfernen", () => {
                current.links.splice(i, 1)
                send({ book })
                draw()
            }, "danger")
        })
        if (current.links.length) el(panel, "small", "Starte den Datenabruf im verknüpften Canvas-Block.")
    }
    draw()
}
