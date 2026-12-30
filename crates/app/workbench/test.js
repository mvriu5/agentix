// Injected only by the ignored Windows integration test.
if (document.querySelector("#root button") && document.body.classList.contains("inline") && !window.testing) {
    window.testing = true
    ;(async () => {
        const check = (flag, label) => {
            if (!flag) throw Error(label)
        }
        document.querySelector("#root button").click()
        check(state.x === 2, "app event")
        check(root.style.top === "-20px" && root.style.left === "-10px" && root.style.width === "900px" && root.style.height === "600px", "Canvas bounds")
        root.dispatchEvent(new WheelEvent("wheel", { ctrlKey: true, deltaY: -90, bubbles: true, cancelable: true }))
        function reset(spec = {}) {
            root.replaceChildren()
            d = spec
            state = d.state = {}
        }
        function checkLayout(name) {
            for (const [w, h] of [
                [516, 330],
                [1200, 560],
            ]) {
                window.fitCanvas(0, 0, w, h)
                check(
                    root.scrollWidth <= root.clientWidth + 1 && root.scrollHeight <= root.clientHeight + 1,
                    name + " overflow " + [w, root.scrollWidth, root.scrollHeight]
                )
                const drawing = root.querySelector(".drawing canvas")
                if (drawing) check(drawing.clientWidth > 150 && Math.abs(drawing.clientWidth / drawing.clientHeight - 12 / 7) < 0.04, name + " ratio")
            }
            window.fitCanvas(-10, -20, 900, 600)
        }
        reset({ cells: { A1: "5", A2: 7, B1: "=SUM(A1:A2)*2", C1: "=C1" } })
        spreadsheet()
        for (const [w, h] of [
            [516, 330],
            [900, 600],
            [1200, 560],
        ]) {
            window.fitCanvas(0, 0, w, h)
            const sheet = root.querySelector(".sheet-view")
            check(root.scrollHeight <= root.clientHeight + 1 && root.scrollWidth <= root.clientWidth + 1, "Sheet outer overflow " + w)
            check(
                sheet.clientHeight > h - 130 && sheet.offsetWidth > w - 34,
                "Sheet size " + [w, sheet.clientWidth, sheet.clientHeight, root.firstElementChild.clientHeight, getComputedStyle(sheet).padding]
            )
            check(sheet.scrollWidth > sheet.clientWidth === (w === 516), "Sheet columns " + w)
        }
        window.fitCanvas(-10, -20, 900, 600)
        let table = root.querySelectorAll("td input")
        check(table[1].value === "24" && table[2].value.startsWith("#"), "Spreadsheet")
        table[0].focus()
        table[0].value = "8"
        table[0].dispatchEvent(new Event("input"))
        check(table[1].value === "30", "Recalculation")
        reset({
            tasks: [
                { id: "a", label: "One", start: "2026-01-01", days: 4 },
                { id: "b", label: "Two", after: "a", start: "2026-01-02", days: 2 },
            ],
        })
        gantt()
        checkLayout("gantt")
        root.querySelectorAll("button")[1].click()
        check(state.tasks[1].start === "2026-01-05", "Schedule")
        reset()
        circuit()
        checkLayout("circuit")
        check(root.textContent.includes("5.000 V"), "Circuit")
        reset()
        whiteboard()
        checkLayout("whiteboard")
        let board = root.querySelector("canvas"),
            rect = board.getBoundingClientRect()
        check(rect.width > 400 && Math.abs(rect.width / rect.height - 12 / 7) < 0.01, "Drawing scale")
        board.setPointerCapture = () => {}
        for (let event of ["pointerdown", "pointermove", "pointerup"])
            board.dispatchEvent(new PointerEvent(event, { clientX: rect.left + (event === "pointerdown" ? 40 : 90), clientY: rect.top + 50 }))
        check(state.strokes[0].points.length === 2, "Whiteboard")
        reset({ markers: [{ label: "Berlin", lat: 52, lon: 13 }] })
        await globe()
        checkLayout("globe")
        check(root.textContent.includes("Berlin"), "Globe")
        reset({ items: [{ html: "A" }, { html: "B" }] })
        await comparison()
        checkLayout("comparison")
        check(root.querySelectorAll("iframe").length === 2, "Slider")
        const book = { active: 0, profiles: [{ name: "Studio", links: [] }] }
        reset({ book, tab: "Willkommen" })
        settings()
        const displayName = root.querySelector("input")
        check(!root.querySelector("nav") && root.querySelectorAll("input").length === 1, "Welcome")
        displayName.value = " "
        displayName.oninput()
        check(root.querySelector("button").disabled, "Empty name")
        displayName.value = " Ada Lovelace "
        displayName.oninput()
        root.querySelector("button").click()
        check(book.profiles[0].name === "Ada Lovelace" && root.querySelector(".avatar").textContent === "AL", "Display name")
        reset({ book })
        settings()
        check(!root.querySelector("select") && root.querySelectorAll("input").length === 1, "Single profile")
        const appearance = root.querySelectorAll(".theme-options button")
        appearance[1].click()
        check(document.documentElement.classList.contains("dark") && appearance[1].getAttribute("aria-pressed") === "true", "Dark mode")
        appearance[0].click()
        check(!document.documentElement.classList.contains("dark"), "Light mode")
        root.querySelectorAll("nav button")[1].click()
        root.querySelector(".primary").click()
        root.querySelector("input").value = "owner/project"
        root.querySelector("select").value = "/forks_count"
        root.querySelector(".primary").click()
        const link = book.profiles[0].links[0]
        check(link.url === "https://api.github.com/repos/owner/project" && link.path === "/forks_count", "GitHub")
        root.querySelectorAll("nav button")[2].click()
        window.showAccounts([
            { provider: "Codex", email: "test@example.org", windows: [{ minutes: 300, percent: 37 }] },
            { provider: "Claude", tokens: 125 },
        ])
        check(root.querySelector("progress").value === 37 && root.textContent.includes("125 Token"), "Account usage")
        check(root.querySelector(".codex .ring").style.getPropertyValue("--usage") === "37%", "Usage ring")
        check(root.querySelectorAll(".claude .meter").length === 2 && !root.querySelector(".claude progress"), "Unknown Claude usage")
        window.showAccounts([{provider:"Claude",windows:[
            {minutes:300,percent:0,reset:Date.now()/1000+3600},
            {minutes:10080,percent:61,reset:Date.now()/1000+7200},
        ]}])
        check(Array.from(root.querySelectorAll(".claude progress"), p => p.value).join(",") === "0,61", "Claude windows")
        check(root.querySelector(".codex progress").value === 37 && !root.textContent.includes("/usage"), "Claude refresh preserves Codex")
        window.showAccounts([{provider:"Claude",windows:[{minutes:300,percent:88,reset:1},{minutes:10080,blocked:true}]}])
        check(!root.querySelector(".claude progress") && root.textContent.includes("Limit erreicht"), "Expired and blocked Claude limits")
        root.classList.remove("settings")
        reset({ text: "**Title**" })
        documentEditor()
        check(root.querySelector("strong")?.textContent === "Title", "Markdown")
        reset({ text: '{"price":4}' })
        jsonTree()
        check(root.textContent.includes("price"), "JSON")
        reset({ items: [{ question: "One", options: ["Yes", "No"], correct: 0 }] })
        quiz()
        root.querySelector("button").click()
        check(state.results[0], "Quiz")
        reset()
        theme()
        check(root.textContent.includes("Kontrast"), "Contrast")
        reset()
        math()
        check(root.textContent.includes("f(0) = 0"), "Formula")
        reset()
        graphEditor()
        root.querySelector("button").click()
        check(d.nodes.length === 1, "Node")
        reset()
        graphEditor(true)
        root.querySelector("button").click()
        check(d.items.length === 1, "Room")
        reset({
            rows: [
                { City: "ABC", Cost: 7 },
                { City: "XYZ", Cost: 6 },
            ],
        })
        await dataExplorer()
        check(state.sum === 13, "Data")
        check(csv('name,cost\n"A,B",7', ",")[1][0] === "A,B", "CSV")
        reset({ html: "<h1>Preview</h1><script>window.bad=1</script>" })
        design()
        await new Promise((resolve) => setTimeout(resolve, 200))
        const frame = root.querySelector("iframe").contentDocument
        check(frame.querySelector("h1") && !frame.querySelector("script"), "Design")
        reset({ tool: "audio", transcript: "0:10 Test" })
        await media()
        check(root.textContent.includes("0:10 Test"), "Media")
        const canvas = document.createElement("canvas")
        canvas.width = canvas.height = 10
        const png = await (await new Promise((r) => canvas.toBlob(r))).arrayBuffer()
        bytes = async () => png
        reset({ files: [{}] })
        await gallery()
        await root.querySelector("img").decode()
        reset()
        bytes = async () =>
            new TextEncoder().encode(
                "%PDF-1.4\n1 0 obj << /Type /Catalog /Pages 2 0 R >> endobj\n2 0 obj << /Type /Pages /Count 1 /Kids [3 0 R] >> endobj\n3 0 obj << /Type /Page /Parent 2 0 R /MediaBox [0 0 100 100] >> endobj\ntrailer << /Size 4 /Root 1 0 R >>\n%%EOF"
            ).buffer
        await pdf()
        check(d.summary.includes("S. 1"), "PDF")
        const sheet = Uint8Array.from(
            atob(
                "UEsDBBQAAAAIAGmlnV1Vd9KZMwAAAEoAAAAYAAAAeGwvd29ya3NoZWV0cy9zaGVldDEueG1ssynPL8ouzkhNLbGzAVMuiSWJdjZF+eV2Nsl2NmV2hkbGNvpldjb6QJ4+WFgfSZ0+QjsAUEsBAhQAFAAAAAgAaaWdXVV30pkzAAAASgAAABgAAAAAAAAAAAAAAAAAAAAAAHhsL3dvcmtzaGVldHMvc2hlZXQxLnhtbFBLBQYAAAAAAQABAEYAAABpAAAAAAA="
            ),
            (c) => c.charCodeAt(0)
        )
        check(workbook(sheet)[0][0][0] === "123", "XLSX")
        reset({ ext: "obj" })
        bytes = async () => new TextEncoder().encode("v 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 3\n").buffer
        await model()
        check(root.querySelector("canvas") && root.textContent.includes("Drahtmodell"), "OBJ")
        const mesh = new Float32Array([0, 0, 0, 1, 0, 0, 0, 1, 0])
        const spec = JSON.stringify({
            asset: { version: "2.0" },
            scenes: [{ nodes: [0] }],
            nodes: [{ mesh: 0 }],
            meshes: [{ primitives: [{ attributes: { POSITION: 0 } }] }],
            buffers: [{ byteLength: 36 }],
            bufferViews: [{ buffer: 0, byteLength: 36 }],
            accessors: [{ bufferView: 0, componentType: 5126, count: 3, type: "VEC3", min: [0, 0, 0], max: [1, 1, 0] }],
        })
        const length = Math.ceil(spec.length / 4) * 4
        const glb = new ArrayBuffer(28 + length + 36)
        new Uint32Array(glb).set([0x46546c67, 2, glb.byteLength, length, 0x4e4f534a])
        new Uint8Array(glb, 20).set(new TextEncoder().encode(spec.padEnd(length)))
        new Uint32Array(glb, 20 + length).set([36, 0x004e4942])
        new Float32Array(glb, 28 + length).set(mesh)
        reset({ ext: "glb" })
        bytes = async () => glb
        await model()
        check(root.querySelector("canvas") && root.textContent.includes("Drahtmodell"), "GLB")
        send({ passed: true })
    })().catch((err) => send({ failure: String(err) + " " + err.stack }))
}
