"use strict"
const root = document.querySelector("#root"),
    notice = document.querySelector("#notice")
const el = (p, tag, text, cls) => {
    let n = document.createElement(tag)
    if (cls) n.className = cls
    if (text != null) n.textContent = String(text)
    p.append(n)
    return n
}
const row = (p) => el(p, "div", null, "row"),
    card = (p) => el(p, "section"),
    btn = (p, t, fn, cls) => {
        let b = el(p, "button", t, cls)
        b.onclick = fn
        return b
    }
const field = (p, v, fn, type = "text") => {
    let i = el(p, "input")
    i.type = type
    i.value = v ?? ""
    i.oninput = () => fn(type === "number" || type === "range" ? +i.value : i.value)
    return i
}
function select(p, list, v, fn) {
    let n = el(p, "select")
    list.forEach((x) => {
        let o = el(n, "option", x.label ?? x)
        o.value = x.value ?? x
    })
    n.value = v
    n.onchange = () => fn(n.value)
    return n
}
function range(p, v, min, max, step, fn) {
    let i = field(p, v, fn, "range")
    Object.assign(i, { min, max, step, value: v })
    return i
}
let timer, d, state
function toast(message) {
    notice.textContent = message
    clearTimeout(timer)
    timer = setTimeout(() => (notice.textContent = ""), 2600)
}
function send(obj) {
    let msg = JSON.stringify(obj)
    if (msg.length > 980000) return toast("Änderung zu groß zum Speichern")
    window.ipc?.postMessage(msg)
}
function save(patch) {
    Object.assign(d, patch)
    send({ patch })
}
function change(values) {
    Object.assign(state, values)
    save({ state: values })
}
function part(v) {
    send({ part: String(v).slice(0, 500) })
}
function fail(err) {
    root.replaceChildren()
    let c = card(root)
    el(c, "h2", "Ansicht nicht verfügbar")
    el(c, "p", err.message || err)
    btn(c, "Erneut versuchen", () => location.reload())
}
window.onunhandledrejection = (e) => fail(e.reason)
window.onerror = (message) => toast(message)
async function bytes(i = 0) {
    let r = await fetch("/file/" + i)
    if (!r.ok) throw Error("Die lokale Datei fehlt. Bitte erneut importieren.")
    return r.arrayBuffer()
}
function popup(title, drawer = false) {
    let m = el(root, "dialog", null, drawer ? "drawer" : "")
    let bar = row(m)
    bar.classList.add("spread")
    el(bar, "strong", title)
    btn(bar, "Schließen", () => m.close())
    m.onclose = () => m.remove()
    m.showModal()
    return m
}
function clean(s, mode = false) {
    return Kit.DOMPurify.sanitize(s, {
        USE_PROFILES: { html: true },
        FORBID_TAGS: ["iframe", "video", "audio", "embed", "object", "form", "link", "base", "meta", ...(mode ? [] : ["style"])],
        FORBID_ATTR: ["srcset", "action", "formaction", "href", "target", "autofocus"],
    })
}
function documentEditor() {
    const bar = row(root),
        grid = el(root, "div", null, "split"),
        a = card(grid),
        b = card(grid)
    el(a, "small", "MARKDOWN")
    const edit = el(a, "textarea")
    edit.style.height = "calc(var(--vh, 1vh) * 68)"
    edit.value = d.text || ""
    b.style.overflow = "auto"
    b.style.maxHeight = "calc(var(--vh, 1vh) * 76)"
    const render = () => {
        b.innerHTML = clean(Kit.marked.parse(edit.value))
    }
    render()
    edit.oninput = () => {
        render()
        save({ text: edit.value })
    }
    btn(
        bar,
        "Auswahl im Chat bearbeiten",
        () => {
            let t = edit.value.slice(edit.selectionStart, edit.selectionEnd)
            if (!t) t = String(getSelection())
            if (!t) return toast("Zuerst Text markieren")
            part("Text " + edit.selectionStart + "–" + edit.selectionEnd + " „" + t + "“")
        },
        "primary"
    )
    for (let mark of ["**", "_", "~~"])
        btn(bar, mark, () => {
            edit.setRangeText(mark + edit.value.slice(edit.selectionStart, edit.selectionEnd) + mark, edit.selectionStart, edit.selectionEnd, "select")
            edit.oninput()
            edit.focus()
        })
    btn(bar, "Lesemodus", () => {
        a.hidden = !a.hidden
        grid.className = a.hidden ? "" : "split"
    })
}
function design() {
    const bar = row(root),
        box = card(root),
        frame = el(box, "iframe")
    frame.sandbox = "allow-same-origin"
    frame.style.height = "calc(var(--vh, 1vh) * 75)"
    const sizes = { Desktop: 1280, Tablet: 768, Mobil: 390 }
    function resize() {
        const w = sizes[state.device] || 1280,
            k = Math.min(1, (box.clientWidth - 40) / w)
        Object.assign(frame.style, {
            width: w + "px",
            maxWidth: "none",
            height: Math.round(((canvasHeight || innerHeight) * 0.73) / k) + "px",
            transform: "scale(" + k + ")",
            transformOrigin: "left top",
            marginLeft: Math.max(0, (box.clientWidth - 40 - w) / 2) + "px",
        })
        box.style.height = (canvasHeight || innerHeight) * 0.73 + 40 + "px"
        box.style.overflow = "hidden"
    }
    for (const device in sizes)
        btn(
            bar,
            device,
            () => {
                change({ device })
                resize()
                for (let x of bar.children) x.classList.toggle("on", x.textContent === device)
            },
            device === (state.device || "Desktop") ? "on" : ""
        )
    el(bar, "small", "Element anklicken, um es im Chat zu bearbeiten")
    frame.onload = () => {
        const doc = frame.contentDocument
        if (!doc) return
        if (/^#[0-9a-f]{6}$/i.test(state.accent)) doc.documentElement.style.setProperty("--accent", state.accent)
        doc.onclick = (e) => {
            e.preventDefault()
            let n = e.target
            part("Design " + n.tagName + " " + (n.id || n.className || "") + " „" + (n.innerText || n.textContent || "").slice(0, 140) + "“")
        }
    }
    frame.srcdoc =
        "<meta charset=utf-8><style>body{margin:0;font:16px system-ui}*:hover{outline:1px solid #2978db;cursor:crosshair}</style>" +
        clean("<div>" + String(d.html || "") + "</div>", true)
    new ResizeObserver(resize).observe(box)
    resize()
}
function jsonTree() {
    const obj = JSON.parse(d.text || JSON.stringify(d.data ?? d.input ?? {}))
    let q = field(row(root), "", draw)
    q.placeholder = "Pfad oder Wert suchen"
    const c = card(root)
    function draw() {
        c.replaceChildren()
        let budget = 4000
        function add(p, k, v, path, depth) {
            if (--budget < 0 || depth > 32) return
            let group = v !== null && typeof v === "object"
            if (!group) {
                if ((path + v).toLowerCase().includes(q.value.toLowerCase())) btn(p, k + " · " + v, () => part(path + " = " + v))
                return
            }
            let t = el(p, "details")
            t.open = depth < 1 || !!q.value
            el(t, "summary", k + " (" + Object.keys(v).length + ")")
            for (let [name, a] of Object.entries(v)) add(t, name, a, path + "/" + name, depth + 1)
            if (t.children.length === 1 && q.value) t.remove()
        }
        add(c, "JSON", obj, "", 0)
        if (budget < 0) el(c, "small", "Anzeige auf 4.000 Einträge begrenzt")
    }
    draw()
}
function quiz() {
    let items = d.items || [],
        i = Number(state.index || 0) % items.length,
        q = items[i]
    if (!q) throw Error("Fragen fehlen")
    root.replaceChildren()
    let c = card(root)
    el(c, "small", i + 1 + " / " + items.length + " · " + Object.values(state.results || {}).filter(Boolean).length + " richtig")
    let progress = el(c, "progress")
    progress.max = items.length
    progress.value = i + 1
    el(c, "h1", q.question)
    let r = row(c)
    const answer = (n) => {
        change({ answer: n, results: { ...state.results, [i]: q.correct === n } })
        quiz()
    }
    if (state.answer == null) {
        ;(q.options || []).forEach((a, n) => btn(r, a, () => answer(n)))
        if (!q.options?.length) btn(r, "Karte umdrehen", () => answer(0), "primary")
    } else {
        el(c, "h2", q.options ? (state.answer === q.correct ? "Richtig" : "Lösung · " + q.options[q.correct]) : "Antwort")
        el(c, "p", q.answer)
        if (!q.options)
            for (let ok of [false, true])
                btn(r, ok ? "Gewusst" : "Wiederholen", () => {
                    change({ results: { ...state.results, [i]: ok } })
                    next()
                })
        else btn(r, "Weiter", next, "primary")
    }
    function next() {
        change({ index: (i + 1) % items.length, answer: null })
        quiz()
    }
    btn(c, "Neu beginnen", () => {
        change({ index: 0, answer: null, results: {} })
        quiz()
    })
}
function theme() {
    const c = card(root),
        bar = row(c),
        demo = card(root),
        colors = state.colors || d.colors || ["#226bcb", "#143153", "#d9e8ff", "#ffffff"]
    function paint() {
        const color = d.selected || colors[0]
        let rgb = color
                .slice(1)
                .match(/../g)
                .map((s) => parseInt(s, 16) / 255)
                .map((v) => (v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4)),
            l = 0.2126 * rgb[0] + 0.7152 * rgb[1] + 0.0722 * rgb[2],
            ratio = Math.max((l + 0.05) / 0.05, 1.05 / (l + 0.05))
        demo.replaceChildren()
        Object.assign(demo.style, { background: color, color: l > 0.179 ? "black" : "white", fontFamily: state.font || "system-ui", padding: "8%" })
        el(demo, "h1", d.sample || "Form und Farbe").style.fontSize = (state.size || 44) + "px"
        el(demo, "p", "Aa Bb Cc · 1234567890")
        el(demo, "strong", color + " · Kontrast " + ratio.toFixed(2) + ":1")
    }
    colors.forEach((v, i) => {
        let group = el(bar, "div")
        field(
            group,
            v,
            (x) => {
                colors[i] = x
                change({ colors })
                save({ selected: x })
                paint()
            },
            "color"
        )
        btn(group, "Wählen", () => {
            save({ selected: colors[i] })
            paint()
        })
    })
    select(bar, ["system-ui", "Georgia", "Arial", "monospace", "Verdana"], state.font || "system-ui", (font) => {
        change({ font })
        paint()
    })
    range(bar, state.size || 44, 18, 96, 1, (size) => {
        change({ size })
        paint()
    })
    paint()
}
function miniapp() {
    root.replaceChildren()
    let left = 300
    const value = (node) => (node.bind === "input" ? d.input : node.bind ? state[node.bind] : node.value)
    function run(a, dialog) {
        if (!a) return
        if (a.type === "open") {
            let m = popup(a.label || "", a.drawer)
            draw(m, a.ui, 0)
            return
        }
        if (a.type === "close") {
            dialog?.close()
            return
        }
        if (a.type === "set" && !a.target) {
            change({ [a.key]: a.value })
            miniapp()
            return
        }
        if (a.type === "append") {
            let entries = state[a.key] || []
            if (entries.length >= 200) return
            change({ [a.key]: [...entries, Object.fromEntries((a.fields || []).map((k) => [k, state[k]]))] })
            miniapp()
            return
        }
        send({ action: a })
    }
    function draw(p, n, depth) {
        if (!n || depth > 12 || --left < 0) return
        if (n.when && state[n.when.key] !== n.when.equals) return
        const v = value(n),
            label = n.label || "",
            go = (a) => run(a, p.closest("dialog"))
        switch (n.type) {
            case "tabs":
            case "navigation": {
                let bar = row(p),
                    selected = n.items.find((it) => it.id === state[n.bind]) || n.items[0]
                for (let item of n.items)
                    btn(
                        bar,
                        item.label,
                        () => {
                            change({ [n.bind]: item.id })
                            miniapp()
                        },
                        item === selected ? "on" : ""
                    )
                draw(p, selected?.ui, depth + 1)
                break
            }
            case "card":
            case "row":
            case "column":
            case "grid": {
                let g = n.type === "card" ? card(p) : el(p, "div", null, n.type === "column" ? "" : n.type)
                if (label) el(g, "h2", label)
                for (let child of n.children || []) draw(g, child, depth + 1)
                break
            }
            case "button": {
                let b = btn(p, label, () => go(n.action), n.primary ? "primary" : "")
                b.oncontextmenu = (e) => {
                    e.preventDefault()
                    let menu = popup(label)
                    for (let item of n.menu || [])
                        btn(menu, item.label, () => {
                            menu.close()
                            go(item.action)
                        })
                    btn(menu, "Im Chat bearbeiten", () => part("Button " + label + " " + (n.id || "")))
                }
                break
            }
            case "menu": {
                let c = el(p, "details")
                el(c, "summary", label || "Aktionen")
                for (let item of n.items) btn(c, item.label, () => go(item.action))
                break
            }
            case "modal":
            case "drawer":
                btn(p, label, () => go({ type: "open", drawer: n.type === "drawer", label, ui: n.ui }))
                break
            case "slider": {
                el(p, "label", label)
                let t = el(p, "output", v)
                range(p, v, n.min ?? 0, n.max ?? 100, n.step ?? 1, (x) => {
                    t.textContent = x
                    change({ [n.bind]: x })
                    if (n.action) go({ ...n.action, value: x })
                }).onchange = () => {
                    if (!p.closest("dialog")) miniapp()
                }
                break
            }
            case "select":
            case "input":
            case "toggle": {
                let l = el(p, "label", label + " ")
                const set = (x) => {
                    change({ [n.bind]: x })
                    if (n.action) go({ ...n.action, value: x })
                    if (!p.closest("dialog")) miniapp()
                }
                if (n.type === "select") select(l, n.options, v, set)
                else if (n.type === "toggle") {
                    let b = el(l, "input")
                    b.type = "checkbox"
                    b.checked = !!v
                    b.onchange = () => set(b.checked)
                } else {
                    let b = field(l, v, (x) => change({ [n.bind]: x }), n.numeric ? "number" : "text")
                    b.onkeydown = (e) => {
                        if (e.key === "Enter") set(state[n.bind])
                    }
                }
                break
            }
            case "list":
                for (const [i, t] of (v || []).entries()) {
                    const line = row(p)
                    el(line, "span", typeof t === "object" ? Object.values(t).join(" · ") : t)
                    btn(line, "Entfernen", () => {
                        change({ [n.bind]: v.filter((_, k) => k !== i) })
                        miniapp()
                    })
                }
                break
            default:
                if (label) el(p, "small", label)
                el(p, n.type === "title" ? "h1" : "p", typeof v === "object" ? JSON.stringify(v) : v, n.type === "metric" ? "large" : "")
                break
        }
    }
    draw(root, d.ui, 0)
}
function csv(text, sep) {
    const rows = []
    let cell = "",
        line = [],
        quote = false
    for (let i = 0; i < text.length; i++) {
        let c = text[i]
        if (c === '"') {
            if (quote && text[i + 1] === '"') {
                cell += '"'
                i++
            } else quote = !quote
        } else if (!quote && (c === sep || c === "\n")) {
            line.push(cell.trim())
            cell = ""
            if (c === "\n") {
                rows.push(line)
                line = []
                if (rows.length > 50000) throw Error("Maximal 50.000 Zeilen")
            }
        } else cell += c
    }
    if (cell || line.length) rows.push([...line, cell.trim()])
    return rows
}
function workbook(buffer) {
    let total = 0
    const zip = Kit.unzipSync(new Uint8Array(buffer), {
        filter: (f) => {
            if (!/^xl\/(sharedStrings|worksheets\/sheet\d+)\.xml$/.test(f.name)) return false
            if ((total += f.originalSize) > 32000000) throw Error("Arbeitsmappe zu groß")
            return true
        },
    })
    const xml = (k) => new DOMParser().parseFromString(Kit.strFromU8(zip[k]), "application/xml")
    let strings = zip["xl/sharedStrings.xml"] ? [...xml("xl/sharedStrings.xml").querySelectorAll("si")].map((n) => n.textContent) : []
    return Object.keys(zip)
        .filter((k) => k.includes("worksheets"))
        .sort()
        .map((k) =>
            [...xml(k).querySelectorAll("row")].map((r) => {
                let line = []
                for (let cell of r.querySelectorAll("c")) {
                    let a = cell.getAttribute("r")?.match(/[A-Z]+/)?.[0] || "A",
                        i = [...a].reduce((n, c) => n * 26 + c.charCodeAt(0) - 64, 0) - 1
                    let v = cell.querySelector("v,is")?.textContent ?? ""
                    if (i < 256) line[i] = cell.getAttribute("t") === "s" ? strings[+v] : v
                }
                return line
            })
        )
}
async function dataExplorer() {
    const shell = card(root),
        top = row(shell),
        content = el(shell, "div")
    let sheets
    if (d.files?.length) {
        let buffer = await bytes()
        sheets =
            d.ext === "xlsx"
                ? workbook(buffer)
                : [
                      (() => {
                          const t = new TextDecoder().decode(buffer)
                          const sep = d.ext === "tsv" ? "\t" : t.split("\n")[0].includes(";") ? ";" : ","
                          return csv(t, sep)
                      })(),
                  ]
    } else {
        let rows = d.rows || d.input || []
        let columns = d.columns || Object.keys(rows[0] || {})
        sheets = [[columns, ...rows.map((r) => (Array.isArray(r) ? r : columns.map((c) => r[c])))]]
    }
    function table(i) {
        content.replaceChildren()
        let [header, ...all] = sheets[i]
        if (!header?.length) throw Error("Keine Spalten gefunden")
        header = Array.from(header, (x, j) => String(x || "Feld " + (j + 1)))
        let sort = -1,
            dir = 1
        const controls = row(content),
            q = field(controls, state.search || "", draw)
        q.placeholder = "Zeilen filtern"
        const group = select(controls, ["Alle Zeilen", ...header], state.group || "Alle Zeilen", draw)
        const metric = select(controls, header, state.metric || header.find((_, i) => Number.isFinite(parseFloat(all[0]?.[i]))) || header[0], draw)
        const output = el(content, "div")
        const number = (v) => Number(String(v ?? 0).replace(",", ".")) || 0
        function draw() {
            output.replaceChildren()
            let rows = all.filter((a) => a.join(" ").toLowerCase().includes(q.value.toLowerCase()))
            if (sort >= 0) rows.sort((a, b) => dir * String(a[sort]).localeCompare(String(b[sort]), "de", { numeric: true }))
            let g = header.indexOf(group.value),
                m = header.indexOf(metric.value)
            let sums = new Map()
            for (let [n, a] of rows.entries()) {
                let k = g >= 0 ? a[g] : (a[0] ?? n)
                sums.set(k, (sums.get(k) || 0) + number(a[m]))
            }
            let series = [...sums].sort((a, b) => b[1] - a[1]).slice(0, 12),
                sum = rows.reduce((n, r) => n + number(r[m]), 0)
            el(output, "h2", rows.length + " Zeilen · Σ " + metric.value + " " + sum.toLocaleString("de"))
            let max = Math.max(1, ...series.map((a) => Math.abs(a[1])))
            let graph = el(output, "div", "", "grid")
            for (let [x, v] of series) {
                let item = el(graph, "div")
                el(item, "small", x + " · " + v.toLocaleString("de"))
                el(item, "div", "", "bar").style.width = (Math.abs(v) / max) * 100 + "%"
            }
            let actions = row(output)
            btn(actions, "Diagramm auf Canvas", () => send({ action: { type: "dataChart" } }))
            btn(actions, "Als Spreadsheet", () => {
                let cells = {}
                ;[header, ...rows.slice(0, 199)].forEach((r, y) => r.slice(0, 26).forEach((v, x) => (cells[String.fromCharCode(65 + x) + (y + 1)] = v)))
                if (rows.length > 199 || header.length > 26) toast("Ausschnitt · 200 Zeilen und 26 Spalten")
                send({ action: { type: "create", kind: "tool", title: d.title, body: { tool: "spreadsheet", cells, state: {} } } })
            })
            const isNumber = x => typeof x === "number" || (typeof x === "string" && /^-?(0|[1-9]\d*)([.,]\d+)?$/.test(x.trim()))
            const addGrid = chart => {
                const sample = rows.slice(0,250)
                const columns = header.slice(0,24).map((label,i) => ({
                    id: "c" + i, label, type: sample.every(r => isNumber(r[i])) ? "number" : "text"
                }))
                if (rows.length > 250 || header.length > 24) toast("Ausschnitt · maximal 250 Zeilen und 24 Spalten")
                if (chart && (!sample.length || !columns.some(c => c.type === "number")))
                    return toast("Für das Diagramm wird eine Zahlenspalte benötigt")
                const values = sample.map(r => Object.fromEntries(columns.map((col,i) =>
                    [col.id, col.type === "number" ? number(r[i]) : String(r[i] ?? "")])))
                send({action:{type:"create", kind:"grid", title:d.title, chart, body:{columns,rows:values}}})
            }
            btn(actions, "Tabelle auf Canvas", () => addGrid(false))
            btn(actions, "Tabelle + Diagramm", () => addGrid(true))
            let t = el(el(output, "div", "", "scroll"), "table"),
                head = el(t, "tr")
            header.forEach(
                (v, j) =>
                    (el(head, "th", v + (sort === j ? (dir > 0 ? " ↑" : " ↓") : "")).onclick = () => {
                        dir = sort === j ? -dir : 1
                        sort = j
                        draw()
                    })
            )
            for (let r of rows.slice(0, 500)) {
                let tr = el(t, "tr")
                header.forEach((_, j) => el(tr, "td", r[j] ?? ""))
                tr.onclick = () => part("Zeile " + r.join(" · "))
            }
            if (rows.length > 500) el(output, "small", "Vorschau der ersten 500 Zeilen")
            change({ group: group.value, metric: metric.value, search: q.value, sum, count: rows.length,
                chart: { labels: series.map(([x]) => String(x)), values: series.map(([,y]) => y) } })
            save({ summary: rows.length + " Zeilen · " + metric.value + " " + sum.toLocaleString("de") })
        }
        draw()
    }
    if (sheets.length > 1)
        select(
            top,
            sheets.map((_, i) => ({ label: "Blatt " + (i + 1), value: i })),
            0,
            (i) => table(+i)
        )
    table(0)
}
function graphEditor(floor = false) {
    const key = floor ? "items" : "nodes",
        items = d[key] || [],
        edges = d.edges || [],
        bar = row(root)
    let selected = 0,
        connecting = false,
        drag
    const box = el(root, "div"),
        svg = document.createElementNS("http://www.w3.org/2000/svg", "svg")
    svg.setAttribute("viewBox", "0 0 960 580")
    svg.setAttribute("class", "stage")
    box.append(svg)
    const controls = card(root)
    function shape(tag, attrs) {
        let n = document.createElementNS(svg.namespaceURI, tag)
        for (let k in attrs) n.setAttribute(k, attrs[k])
        svg.append(n)
        return n
    }
    const write = () => save({ [key]: items, edges, selected: items[selected]?.id ?? "" })
    const point = (e) => new DOMPoint(e.clientX, e.clientY).matrixTransform(svg.getScreenCTM().inverse())
    function draw() {
        svg.replaceChildren()
        if (floor) shape("rect", { x: 18, y: 18, width: 924, height: 544, fill: "none", stroke: "#32455e", "stroke-width": 6 })
        for (let [a, b] of edges) {
            let s = items.find((n) => n.id === a),
                t = items.find((n) => n.id === b)
            if (!s || !t) continue
            let x = s.x + (s.w || 150),
                y = s.y + 32,
                x2 = t.x,
                y2 = t.y + 32
            shape("path", {
                d: "M" + x + " " + y + " C" + (x + 90) + " " + y + " " + (x2 - 90) + " " + y2 + " " + x2 + " " + y2,
                stroke: "#699dda",
                "stroke-width": 3,
                fill: "none",
            })
        }
        items.forEach((n, i) => {
            const w = n.w || 150,
                h = n.h || 64
            const r = shape("rect", {
                x: n.x,
                y: n.y,
                width: w,
                height: h,
                rx: floor ? 5 : 12,
                fill: n.room ? "#f1f5f9" : i === selected ? "#eaf3ff" : "#fff",
                stroke: i === selected ? "#2672cb" : "#acb8c5",
                "stroke-width": 2,
            })
            r.style.cursor = "grab"
            const text = (x, y, t) => (shape("text", { x, y, fill: "#24405f", "font-size": 14, "pointer-events": "none" }).textContent = t)
            text(n.x + 12, n.y + 24, n.label)
            text(n.x + 12, n.y + 45, floor ? w / 100 + " × " + h / 100 + " m" : n.detail || "Eingang → Ausgang")
            if (!floor)
                for (let x of [n.x, n.x + w]) {
                    let port = shape("circle", { cx: x, cy: n.y + 32, r: 7, fill: connecting && i !== selected ? "#24956b" : "#3979c4", cursor: "pointer" })
                    port.onpointerdown = (e) => {
                        if (connecting && i !== selected) {
                            r.onpointerdown(e)
                            return
                        }
                        selected = i
                        connecting = !connecting
                        link.textContent = connecting ? "Ziel anklicken …" : "Verbinden"
                        draw()
                        edit()
                    }
                }
            r.onpointerdown = (e) => {
                if (connecting && selected !== i) {
                    edges.push([items[selected].id, n.id])
                    connecting = false
                    link.textContent = "Verbinden"
                    write()
                    draw()
                    return
                }
                selected = i
                let p = point(e)
                drag = { x: p.x - n.x, y: p.y - n.y }
                svg.setPointerCapture(e.pointerId)
                draw()
                edit()
            }
        })
    }
    svg.onpointermove = (e) => {
        if (!drag) return
        let p = point(e),
            n = items[selected]
        n.x = Math.min(940 - (n.w || 150), Math.max(20, Math.round((p.x - drag.x) / 5) * 5))
        n.y = Math.min(560 - (n.h || 64), Math.max(20, Math.round((p.y - drag.y) / 5) * 5))
        draw()
    }
    svg.onpointerup = svg.onpointercancel = () => {
        drag = null
        write()
    }
    function edit() {
        controls.replaceChildren()
        let n = items[selected]
        if (!n) return
        let r = row(controls)
        field(r, n.label, (x) => {
            n.label = x
            write()
            draw()
        })
        if (floor)
            for (let k of ["w", "h"]) {
                el(r, "small", k === "w" ? "Breite (cm)" : "Tiefe (cm)")
                field(
                    r,
                    n[k] || (k === "w" ? 150 : 64),
                    (x) => {
                        n[k] = Math.max(25, Math.min(x, k === "w" ? 940 - n.x : 560 - n.y))
                        write()
                        draw()
                    },
                    "number"
                )
            }
        else
            field(r, n.detail, (x) => {
                n.detail = x
                write()
                draw()
            })
        btn(r, "Im Chat bearbeiten", () => part(key + "[" + selected + "] " + n.label))
        btn(r, "Entfernen", () => {
            for (let i = edges.length - 1; i >= 0; i--) if (edges[i].includes(n.id)) edges.splice(i, 1)
            items.splice(selected, 1)
            selected = 0
            write()
            draw()
            edit()
        })
    }
    btn(
        bar,
        floor ? "+ Möbel" : "+ Node",
        () => {
            items.push({
                id: String(Date.now()),
                label: floor ? "Tisch" : "Schritt",
                x: 40 + ((items.length * 22) % 660),
                y: 60 + ((items.length * 35) % 390),
                w: 150,
                h: 70,
            })
            selected = items.length - 1
            write()
            draw()
            edit()
        },
        "primary"
    )
    const link = floor
        ? null
        : btn(bar, "Verbinden", () => {
              if (items.length) {
                  connecting = !connecting
                  link.textContent = connecting ? "Ziel anklicken …" : "Verbinden"
              }
          })
    if (!floor)
        btn(bar, "Letzte Verbindung lösen", () => {
            edges.pop()
            write()
            draw()
        })
    else {
        btn(bar, "+ Raum", () => {
            items.unshift({ id: String(Date.now()), label: "Raum", room: true, x: 35, y: 35, w: 360, h: 300 })
            selected = 0
            draw()
            edit()
            write()
        })
        el(bar, "small", "9,2 × 5,4 m · Raster 5 cm")
    }
    draw()
    edit()
}
// Crop in source pixels, accounting for the letterbox around object-fit: contain.
function stageImage(source, width, height, points = []) {
    const w = source.naturalWidth || source.width, h = source.naturalHeight || source.height
    if (!w || !h || !width || !height) return toast("Bild wird geladen")
    const fit = Math.min(width / w, height / h)
    let left = 0, top = 0, right = w, bottom = h
    if (points.length) {
        left = w
        top = h
        right = bottom = 0
        for (const [x,y] of points) {
            const u = (x - 0.5) * width / fit + w / 2, v = (y - 0.5) * height / fit + h / 2
            left = Math.min(left,u)
            right = Math.max(right,u)
            top = Math.min(top,v)
            bottom = Math.max(bottom,v)
        }
        left = Math.max(0,left)
        right = Math.min(w,right)
        top = Math.max(0,top)
        bottom = Math.min(h,bottom)
    }
    const sw = right-left, sh = bottom-top
    if (!(sw >= 1 && sh >= 1)) return toast("Bitte einen Bereich im Bild umkreisen")
    const out = document.createElement("canvas")
    try {
        for (const limit of [1400, 960, 640]) {
            const scale = Math.min(1,limit/Math.max(sw,sh))
            out.width = Math.max(1, Math.round(sw*scale))
            out.height = Math.max(1, Math.round(sh*scale))
            const ctx = out.getContext("2d")
            ctx.fillStyle = "white"
            ctx.fillRect(0,0,out.width,out.height)
            ctx.drawImage(source,left,top,sw,sh,0,0,out.width,out.height)
            const jpeg = out.toDataURL("image/jpeg",0.88)
            if (jpeg.length < 950000) return send({preview:jpeg.split(",")[1]})
        }
        toast("Ausschnitt zu groß")
    } catch { toast("Bild lässt sich nicht ausschneiden") }
}
async function gallery() {
    const files = d.files || [],
        urls = files.length
            ? await Promise.all(files.map(async (f, i) => URL.createObjectURL(new Blob([await bytes(i)]))))
            : (d.items || []).map((x) => x.src).filter((x) => /^https:\/\//.test(x))
    if (!urls.length) throw Error("Keine Bilder vorhanden")
    let i = state.index % urls.length || 0
    const bar = row(root),
        frame = card(root),
        wrap = el(frame, "div"),
        thumbs = row(root)
    wrap.style.position = "relative"
    let img = el(wrap, "img"),
        layer = el(wrap, "canvas")
    Object.assign(img.style, { width: "100%", height: "calc(var(--vh, 1vh) * 58)" })
    Object.assign(layer.style, { position: "absolute", inset: "0", width: "100%", height: "100%", touchAction: "none" })
    const analysis = row(frame)
    img.onload = () => {
        analysis.replaceChildren()
        let dims = img.naturalWidth + " × " + img.naturalHeight + " px"
        el(analysis, "small", dims)
        draw()
        if (!files.length) return
        let c = document.createElement("canvas")
        c.width = c.height = 64
        let ctx = c.getContext("2d")
        ctx.drawImage(img, 0, 0, 64, 64)
        let pixels = ctx.getImageData(0, 0, 64, 64).data
        let hist = new Map(),
            l = 0,
            n = 0
        for (let j = 0; j < pixels.length; j += 4) {
            if (pixels[j + 3] < 120) continue
            n++
            let [r, g, b] = pixels.subarray(j, j + 3)
            l += 0.2126 * r + 0.7152 * g + 0.0722 * b
            let k = "#" + [r, g, b].map((x) => (Math.round(x / 17) * 17).toString(16).padStart(2, "0")).join("")
            hist.set(k, (hist.get(k) || 0) + 1)
        }
        let palette = [...hist]
            .sort((a, b) => b[1] - a[1])
            .slice(0, 5)
            .map((x) => x[0])
        let light = "Helligkeit " + Math.round(l / Math.max(1, n) / 2.55) + " %"
        el(analysis, "small", light)
        for (let color of palette) {
            let chip = btn(analysis, "", () => part("Bild " + (i + 1) + " · Farbe " + color))
            chip.title = color
            chip.style.background = color
            chip.style.height = "24px"
        }
        if (palette.length)
            btn(analysis, "Palette erstellen", () =>
                send({ action: { type: "create", kind: "tool", title: "Bildfarben", body: { tool: "theme", colors: palette, state: {} } } })
            )
        save({ summary: urls.length + " Bilder · " + dims + " · " + light + " · " + palette.join(" ") })
    }
    const note = el(frame, "textarea")
    note.placeholder = "Bildnotiz"
    note.style.minHeight = "66px"
    let marks = d.marks || {},
        notes = d.notes || {},
        stroke
    function draw() {
        layer.width = layer.clientWidth
        layer.height = layer.clientHeight
        let ctx = layer.getContext("2d")
        ctx.strokeStyle = "#2875da"
        ctx.lineWidth = 3
        ctx.lineCap = "round"
        for (let line of marks[i] || []) {
            ctx.beginPath()
            for (let [x, y] of line) ctx.lineTo(x * layer.width, y * layer.height)
            ctx.stroke()
        }
    }
    layer.onpointerdown = (e) => {
        stroke = []
        ;(marks[i] ??= []).push(stroke)
        layer.setPointerCapture(e.pointerId)
    }
    layer.onpointermove = (e) => {
        if (stroke && stroke.length < 800) {
            stroke.push([+(e.offsetX / layer.width).toFixed(3), +(e.offsetY / layer.height).toFixed(3)])
            draw()
        }
    }
    layer.onpointerup = layer.onpointercancel = () => {
        stroke = null
        save({ marks })
    }
    note.oninput = () => {
        notes[i] = note.value
        save({ notes })
    }
    let count = el(bar, "strong")
    function show(x) {
        i = (x + urls.length) % urls.length
        img.src = urls[i]
        note.value = notes[i] || ""
        count.textContent = i + 1 + " / " + urls.length
        draw()
        change({ index: i })
        save({ selected: i })
    }
    btn(bar, "←", () => show(i - 1))
    btn(bar, "→", () => show(i + 1))
    btn(bar, "Vollbild", () => wrap.requestFullscreen())
    btn(bar, "Strich zurück", () => {
        marks[i]?.pop()
        draw()
        save({ marks })
    })
    btn(bar, "Bild anhängen", () => stageImage(img,layer.width,layer.height))
    btn(bar, "Markierung anhängen", () => {
        const points = marks[i]?.at(-1)
        if (!points?.length) return toast("Erst die Stelle im Bild umkreisen")
        stageImage(img,layer.width,layer.height,points)
    })
    if (files.length > 1)
        btn(bar, "Vergleich auf Canvas", () =>
            send({
                action: {
                    type: "create",
                    kind: "tool",
                    title: "Bildvergleich",
                    body: { tool: "comparison", files: [files[i], files[(i + 1) % files.length]], state: {} },
                },
            })
        )
    if (urls.length > 1)
        btn(bar, "Vorher / Nachher", () => {
            const m = popup("Vergleich")
            m.style.width = "92vw"
            let stage = el(m, "div")
            stage.style.position = "relative"
            let first = el(stage, "img"),
                second = el(stage, "img")
            first.src = urls[i]
            second.src = urls[(i + 1) % urls.length]
            for (let n of [first, second]) Object.assign(n.style, { width: "100%", height: "calc(var(--vh, 1vh) * 60)" })
            Object.assign(second.style, { position: "absolute", inset: "0", clipPath: "inset(0 50% 0 0)" })
            range(m, 50, 0, 100, 1, (x) => (second.style.clipPath = "inset(0 " + (100 - x) + "% 0 0)")).style.width = "100%"
        })
    urls.forEach((url, j) => {
        let b = btn(thumbs, "", () => show(j))
        let n = el(b, "img")
        n.src = url
        Object.assign(n.style, { height: "54px", width: "74px", objectFit: "cover" })
    })
    new ResizeObserver(draw).observe(wrap)
    show(i)
}
async function pdf() {
    const lib = await import("/pdf.min.mjs")
    lib.GlobalWorkerOptions.workerSrc = "/pdf.worker.min.mjs"
    const doc = await lib.getDocument({ data: await bytes(), isEvalSupported: false, useWasm: false }).promise
    let i = 1,
        token = 0
    const top = row(root),
        body = el(root, "div", null, "split"),
        a = card(body),
        info = card(body),
        count = el(top, "strong")
    const canvas = el(a, "canvas"),
        text = el(a, "details")
    el(text, "summary", "Seitentext")
    const para = el(text, "p")
    async function show(n) {
        i = Math.max(1, Math.min(doc.numPages, n))
        passage = ""
        canvas.width = 0
        para.textContent = ""
        let key = ++token,
            page = await doc.getPage(i)
        if (token !== key) return
        let v = page.getViewport({ scale: 1 }),
            scale = Math.min(2, 1500 / Math.max(v.width, v.height))
        v = page.getViewport({ scale })
        let tmp = document.createElement("canvas")
        tmp.width = v.width
        tmp.height = v.height
        count.textContent = i + " / " + doc.numPages
        await page.render({ canvasContext: tmp.getContext("2d"), viewport: v }).promise
        let words = (await page.getTextContent()).items.map((t) => t.str).join(" ")
        if (token !== key) return
        canvas.width = tmp.width
        canvas.height = tmp.height
        canvas.getContext("2d").drawImage(tmp, 0, 0)
        para.textContent = words
        save({ selected: i })
    }
    btn(top, "←", () => show(i - 1))
    btn(top, "→", () => show(i + 1))
    let passage = ""
    para.onpointerup = () => {
        const sel = window.getSelection()
        passage = para.contains(sel.anchorNode) && para.contains(sel.focusNode) ? sel.toString().trim() : ""
    }
    btn(top, "Textstelle übernehmen", () => {
        if (!passage) return toast("Im Seitentext zuerst eine Passage markieren")
        send({part: "PDF S. " + i + " · " + passage.slice(0,5900)})
    })
    btn(top, "Seite anhängen", () => stageImage(canvas,canvas.width,canvas.height))
    btn(top, "Vergrößern", () => {
        info.hidden = !info.hidden
        body.className = info.hidden ? "" : "split"
    })
    await show(1)
    el(info, "h2", "Kurzüberblick")
    el(info, "small", "Textauszüge mit Seitenverweisen · bis zu 60 Seiten")
    let summary = []
    for (let n = 1; n <= Math.min(doc.numPages, 60); n++) {
        let page = await doc.getPage(n)
        let t = (await page.getTextContent()).items
            .map((x) => x.str)
            .join(" ")
            .replace(/\s+/g, " ")
            .trim()
        let terms = t.toLowerCase().match(/\p{L}{5,}/gu) || [],
            freq = new Map()
        for (let key of terms) freq.set(key, 1 + (freq.get(key) || 0))
        let sentences = t.split(/(?<=[.!?])\s+/).filter((s) => s.length > 55 && s.length < 500)
        let score = (s) => (s.toLowerCase().match(/\p{L}{5,}/gu) || []).reduce((a, k) => a + (freq.get(k) || 0), 0) / Math.sqrt(s.length)
        let quote = sentences.map((s) => [s, score(s)]).sort((a, b) => b[1] - a[1])[0]?.[0] || t || "Kein eingebetteter Text"
        btn(info, "S. " + n, () => show(n))
        el(info, "p", quote.slice(0, 230))
        summary.push("[S. " + n + "] " + quote.slice(0, 230))
    }
    save({ summary: summary.join("\n") })
}
async function media() {
    let c = card(root),
        player = el(c, d.tool === "video" ? "video" : "audio")
    player.controls = true
    player.style.width = "100%"
    let buffer = d.files?.length ? await bytes() : null,
        type = { mp3: "audio/mpeg", m4a: "audio/mp4", mov: "video/quicktime" }[d.ext] || d.tool + "/" + d.ext
    if (!buffer) {
        btn(c, "Datei importieren", () => send({ attach: true }))
    } else player.src = URL.createObjectURL(new Blob([buffer], { type }))
    player.onerror = () => toast("Codec auf diesem Gerät nicht unterstützt")
    let wave = el(c, "canvas")
    wave.width = 1280
    wave.height = 110
    wave.style.width = "100%"
    wave.style.cursor = "pointer"
    let ctx = wave.getContext("2d"),
        peaks = []
    const paint = () => {
        ctx.clearRect(0, 0, 1280, 110)
        for (let [i, v] of peaks.entries()) {
            ctx.fillStyle = i / 320 < player.currentTime / player.duration ? "#2567bd" : "#bfcee2"
            ctx.fillRect(i * 4, 55 - v, 3, 2 * v)
        }
    }
    wave.onclick = (e) => {
        if (player.duration) player.currentTime = (player.duration * e.offsetX) / wave.clientWidth
    }
    player.ontimeupdate = paint
    let list = d.chapters || [],
        bar = row(c),
        label = field(bar, "", () => {})
    label.placeholder = "Kapitel hinzufügen"
    const dest = el(c, "div")
    const time = (t) => Math.floor(t / 60) + ":" + String(Math.floor(t % 60)).padStart(2, "0")
    function draw() {
        dest.replaceChildren()
        for (let [i, v] of list.entries()) {
            let r = row(dest)
            btn(r, time(v.time) + " · " + v.label, () => {
                player.currentTime = v.time
                player.play()
            })
            btn(r, "×", () => {
                list.splice(i, 1)
                save({ chapters: list })
                draw()
            })
        }
    }
    btn(bar, "Marke setzen", () => {
        list.push({ time: player.currentTime, label: label.value || "Kapitel " + (list.length + 1) })
        list.sort((a, b) => a.time - b.time)
        save({ chapters: list })
        label.value = ""
        draw()
    })
    draw()
    el(c, "h2", "Transkript")
    let tx = el(c, "textarea")
    tx.placeholder = "Zeitmarken im Format 01:23 Text"
    tx.value = d.transcript || ""
    let links = row(c)
    function lines() {
        links.replaceChildren()
        for (let v of tx.value.split("\n")) {
            let m = v.match(/^(\d+):(\d\d)\s+(.*)/)
            if (m)
                btn(links, v.slice(0, 95), () => {
                    player.currentTime = 60 * +m[1] + +m[2]
                    player.play()
                })
        }
    }
    tx.oninput = () => {
        save({ transcript: tx.value })
        lines()
    }
    lines()
    if (!buffer) return
    if (buffer.byteLength > 48e6) {
        toast("Wellenform nur bis 48 MB")
        return
    }
    try {
        const audio = await new OfflineAudioContext(1, 1, 16000).decodeAudioData(buffer)
        const samples = audio.getChannelData(0)
        for (let i = 0; i < 320; i++) {
            let max = 0
            for (let j = Math.floor((i * samples.length) / 320); j < ((i + 1) * samples.length) / 320; j += 4) max = Math.max(max, Math.abs(samples[j] || 0))
            peaks.push(Math.max(2, 50 * max))
        }
        paint()
        if (d.localAsr)
            btn(bar, "Deutsch transkribieren", (e) => {
                let b = e.target
                b.disabled = true
                b.textContent = "Transkribiere …"
                let i = 0
                window.audioFailed = (err) => {
                    toast(err)
                    b.disabled = false
                    b.textContent = "Erneut versuchen"
                }
                window.audioNext = (text) => {
                    if (text) {
                        tx.value += (tx.value ? "\n" : "") + time(i / 16000) + " " + text
                        tx.oninput()
                    }
                    i += 160000
                    if (i < samples.length) chunk()
                    else {
                        b.disabled = false
                        b.textContent = "Fertig"
                    }
                }
                function chunk() {
                    let arr = new Int16Array(samples.slice(i, i + 160000).map((x) => Math.max(-1, Math.min(1, x)) * 32767))
                    let s = ""
                    let u = new Uint8Array(arr.buffer)
                    for (let n = 0; n < u.length; n += 8000) s += String.fromCharCode(...u.subarray(n, n + 8000))
                    send({ audio: btoa(s) })
                }
                chunk()
            })
    } catch {
        toast("Für dieses Format ist keine Wellenform verfügbar")
    }
}
async function model() {
    const { T, OBJLoader, GLTFLoader, OrbitControls } = Kit,
        c = card(root),
        bar = row(c),
        renderer = new T.WebGLRenderer({ antialias: true, alpha: true })
    renderer.setPixelRatio(Math.min(2, devicePixelRatio))
    c.append(renderer.domElement)
    const scene = new T.Scene(),
        camera = new T.PerspectiveCamera(42, 1, 0.01, 1000),
        controls = new OrbitControls(camera, renderer.domElement)
    let bytesIn = await bytes(),
        object
    if (d.ext === "obj") object = new OBJLoader().parse(new TextDecoder().decode(bytesIn))
    else {
        const manager = new T.LoadingManager()
        manager.setURLModifier((u) => {
            if (!/^(blob:|data:)/.test(u)) throw Error("Externe Modelldatei nicht zugelassen")
            return u
        })
        object = (await new GLTFLoader(manager).parseAsync(bytesIn, "")).scene
    }
    let bounds = new T.Box3().setFromObject(object),
        scale = 4 / Math.max(0.0001, bounds.getSize(new T.Vector3()).length())
    const group = new T.Group()
    object.position.sub(bounds.getCenter(new T.Vector3()))
    group.add(object)
    group.scale.setScalar(scale)
    scene.add(group, new T.HemisphereLight(0xffffff, 0x8292ae, 2.1))
    let light = new T.DirectionalLight(0xffffff, 2.6)
    light.position.set(3, 5, 4)
    scene.add(light)
    const draw = () => renderer.render(scene, camera)
    controls.addEventListener("change", draw)
    function reset() {
        camera.position.set(3, 2, 5)
        controls.target.set(0, 0, 0)
        controls.update()
        draw()
    }
    reset()
    btn(bar, "Zurücksetzen", reset)
    btn(bar, "Drahtmodell", () => {
        object.traverse((n) => {
            if (n.material) for (let m of [].concat(n.material)) m.wireframe = !m.wireframe
        })
        draw()
    })
    new ResizeObserver(() => {
        let w = c.clientWidth - 40,
            h = (canvasHeight || innerHeight) * 0.68
        renderer.setSize(w, h)
        camera.aspect = w / h
        camera.updateProjectionMatrix()
        draw()
    }).observe(c)
    renderer.domElement.ondblclick = (e) => {
        let ray = new T.Raycaster(),
            r = renderer.domElement.getBoundingClientRect()
        ray.setFromCamera(new T.Vector2((e.offsetX / r.width) * 2 - 1, 1 - (e.offsetY / r.height) * 2), camera)
        let hit = ray.intersectObject(object, true)[0]
        if (hit) part("3D · " + (hit.object.name || hit.object.id) + " · Fläche " + hit.faceIndex)
    }
}
function math() {
    const c = card(root),
        bar = row(c),
        f = field(bar, state.formula || d.formula || "a*sin(x)+b", draw)
    let a = state.a ?? 1,
        b = state.b ?? 0,
        zoom = state.zoom ?? 40
    let info = el(c, "p"),
        canvas = el(c, "canvas", null, "stage")
    canvas.width = 1000
    canvas.height = 540
    let ctx = canvas.getContext("2d")
    function compile(src) {
        if (src.length > 160) throw Error()
        const tokens = src.replace(/\s/g, "").match(/[a-z]+|(?:\d+\.?\d*|\.\d+)|./gi) || []
        let i = 0
        function expr(min = 0) {
            let t = tokens[i++],
                fn
            if (t === "(") {
                fn = expr()
                if (tokens[i++] !== ")") throw Error()
            } else if (t === "-") {
                const child = expr(3)
                fn = (x) => -child(x)
            } else if (["sin", "cos", "tan", "log", "abs", "sqrt", "exp"].includes(t)) {
                if (tokens[i++] !== "(") throw Error()
                const v = expr()
                if (tokens[i++] !== ")") throw Error()
                fn = (x) => Math[t](v(x))
            } else if (["x", "a", "b", "pi"].includes(t)) fn = (x) => ({ x, a, b, pi: Math.PI })[t]
            else if (Number.isFinite(Number(t))) fn = () => Number(t)
            else throw Error()
            while (i < tokens.length) {
                let op = tokens[i],
                    p = { "+": 1, "-": 1, "*": 2, "/": 2, "^": 3 }[op]
                if (!p || p < min) break
                i++
                let lhs = fn,
                    rhs = expr(op === "^" ? p : p + 1)
                fn = (x) => {
                    let l = lhs(x),
                        r = rhs(x)
                    return op === "+" ? l + r : op === "-" ? l - r : op === "*" ? l * r : op === "/" ? l / r : l ** r
                }
            }
            return fn
        }
        let fn = expr()
        if (i !== tokens.length) throw Error()
        return fn
    }
    function draw() {
        ctx.clearRect(0, 0, 1000, 540)
        ctx.fillStyle = "#a6b0bd"
        ctx.fillRect(0, 270, 1000, 2)
        ctx.fillRect(500, 0, 2, 540)
        try {
            let fn = compile(f.value)
            ctx.strokeStyle = "#2671cb"
            ctx.lineWidth = 3
            ctx.beginPath()
            for (let x = 0; x < 1000; x++) {
                let y = 270 - zoom * fn((x - 500) / zoom)
                if (!isFinite(y) || Math.abs(y) > 4000) {
                    ctx.stroke()
                    ctx.beginPath()
                } else ctx.lineTo(x, y)
            }
            ctx.stroke()
            info.textContent = "a = " + a + " · b = " + b + " · f(0) = " + fn(0).toFixed(3)
            change({ formula: f.value, a, b, zoom })
        } catch {
            info.textContent = "Formel prüfen · z. B. a*x^2+b"
        }
    }
    for (let k of ["a", "b", "Zoom"]) {
        el(bar, "small", k)
        range(bar, k === "a" ? a : k === "b" ? b : zoom, k === "Zoom" ? 10 : -10, k === "Zoom" ? 120 : 10, k === "Zoom" ? 2 : 0.1, (v) => {
            if (k === "a") a = v
            else if (k === "b") b = v
            else zoom = v
            draw()
        })
    }
    canvas.onpointermove = (e) => {
        let x = ((e.offsetX / canvas.clientWidth) * 1000 - 500) / zoom
        try {
            info.textContent = "x = " + x.toFixed(2) + " · f(x) = " + compile(f.value)(x).toFixed(3)
        } catch {}
    }
    draw()
}
document.addEventListener("keydown", (e) => {
    if (!canvasHeight || document.querySelector("dialog[open]")) return
    const key = e.key === "Escape" ? e.key : e.key.toLowerCase()
    if (key === "Escape" || ((e.ctrlKey || e.metaKey) && ["b", "0", "+", "-", "="].includes(key))) {
        e.preventDefault()
        send({ canvasKey: key })
    }
})
let canvasHeight = 0
window.fitCanvas = (x, y, w, h) => {
    canvasHeight = h
    document.body.classList.add("inline")
    Object.assign(root.style, { left: x + "px", top: y + "px", width: w + "px", height: h + "px" })
    document.documentElement.style.setProperty("--vh", h / 100 + "px")
}
// Scroll the closest scrollable widget first. At its edge the canvas takes over.
document.addEventListener(
    "wheel",
    (e) => {
        if (!canvasHeight || document.querySelector("dialog[open]")) return
        const unit = e.deltaMode === 1 ? 18 : e.deltaMode === 2 ? canvasHeight : 1
        let x = e.deltaX * unit,
            y = e.deltaY * unit
        if (e.shiftKey && !x) {
            x = y
            y = 0
        }
        if (!e.ctrlKey && !e.metaKey) {
            if (e.defaultPrevented) return
            for (let n = e.target; n && n !== document.body; n = n.parentElement) {
                let horizontal = Math.abs(x) > Math.abs(y)
                let start = horizontal ? n.scrollLeft : n.scrollTop,
                    end = horizontal ? n.scrollWidth - n.clientWidth : n.scrollHeight - n.clientHeight
                let axis = horizontal ? "overflowX" : "overflowY"
                if (/auto|scroll/.test(getComputedStyle(n)[axis]) && ((horizontal ? x : y) > 0 ? start + 1 < end : start > 0)) return
            }
        }
        e.preventDefault()
        send({ wheel: [x, y, e.clientX, e.clientY, e.ctrlKey || e.metaKey] })
    },
    { passive: false }
)
window.syncTool = (spec) => {
    if (!d || spec.tool !== d.tool) return
    if (
        [
            "spreadsheet",
            "gantt",
            "globe",
            "comparison",
            "circuit",
            "whiteboard",
            "design",
            "app",
            "document",
            "quiz",
            "math",
            "theme",
            "data",
            "nodes",
            "floorplan",
            "json",
        ].includes(d.tool)
    ) {
        main({ ...spec, title: d.title, localAsr: d.localAsr })
    }
}
async function main(spec) {
    d = spec || (await (await fetch("/data")).json())
    state = d.state || {}
    root.replaceChildren()
    const handlers = {
        settings,
        spreadsheet,
        gantt,
        globe,
        comparison,
        circuit,
        whiteboard,
        app: miniapp,
        design,
        document: documentEditor,
        json: jsonTree,
        quiz,
        theme,
        nodes: () => graphEditor(false),
        floorplan: () => graphEditor(true),
        data: dataExplorer,
        gallery,
        pdf,
        video: media,
        audio: media,
        math,
        model,
    }
    if (!Object.hasOwn(handlers, d.tool)) throw Error("Werkzeug unbekannt")
    await handlers[d.tool]()
}
main()
