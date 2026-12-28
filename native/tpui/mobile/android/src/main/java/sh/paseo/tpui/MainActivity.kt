package sh.paseo.tpui

import android.Manifest
import android.app.Activity
import android.content.Intent
import android.content.pm.PackageManager
import android.graphics.Color
import android.os.Build
import android.os.Bundle
import android.text.InputType
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.view.inputmethod.EditorInfo
import android.view.WindowInsets
import android.widget.*
import android.window.OnBackInvokedDispatcher
import com.journeyapps.barcodescanner.ScanIntentResult
import com.journeyapps.barcodescanner.ScanOptions
import org.json.JSONObject

class MainActivity : Activity() {
    companion object {
        private const val SCAN_REQUEST = 2
        init { System.loadLibrary("tpui_mobile") }
    }
    private external fun exchange(action: String, arg: String = "", extra: String = ""): String?

    private val accent = Color.rgb(123, 219, 205)
    private val muted = Color.rgb(170, 179, 192)
    private val root by lazy { column() }
    private val prefs by lazy { getPreferences(MODE_PRIVATE) }
    private var snapshot = JSONObject()
    private var selected = ""
    private val drafts = mutableMapOf<String, String>()
    private var sending = ""
    private var query = ""
    private var afterPermission: (() -> Unit)? = null
    private var endpointInput: EditText? = null
    private var lastEndpoint: String? = null
    private lateinit var list: ListView
    private lateinit var composer: EditText
    private lateinit var send: Button
    private lateinit var notice: TextView
    private var previousLines = ""

    private fun dp(value: Int) = (value * resources.displayMetrics.density).toInt()
    private fun column() = LinearLayout(this).apply { orientation = LinearLayout.VERTICAL }
    private fun row() = LinearLayout(this).apply { gravity = Gravity.CENTER_VERTICAL }
    private fun LinearLayout.fill(view: View) {
        val vertical = orientation == LinearLayout.VERTICAL
        addView(view, LinearLayout.LayoutParams(if (vertical) -1 else 0, if (vertical) 0 else -2, 1f))
    }
    private fun label(value: String, size: Float = 16f, color: Int = Color.WHITE) =
        TextView(this).apply {
            text = value
            textSize = size
            setTextColor(color)
            setPadding(0, dp(6), 0, dp(6))
        }
    private fun button(title: String, click: () -> Unit) = Button(this).apply {
        text = title
        isAllCaps = false
        setTextColor(accent)
        setOnClickListener { click() }
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        root.setBackgroundColor(Color.rgb(17, 22, 30))
        root.setOnApplyWindowInsetsListener { _, insets ->
            if (Build.VERSION.SDK_INT >= 30) {
                val edges = insets.getInsets(WindowInsets.Type.systemBars() or WindowInsets.Type.ime() or WindowInsets.Type.displayCutout())
                root.setPadding(edges.left + dp(18), edges.top + dp(12), edges.right + dp(18), edges.bottom + dp(10))
            } else root.setPadding(dp(18), dp(12), dp(18), dp(10))
            insets
        }
        if (Build.VERSION.SDK_INT >= 33) {
            onBackInvokedDispatcher.registerOnBackInvokedCallback(OnBackInvokedDispatcher.PRIORITY_DEFAULT) { back() }
        }
        setContentView(root)
        login()
    }

    @Deprecated("For Android 12 and earlier")
    override fun onBackPressed() = back()

    private fun back() {
        if (selected.isEmpty()) finish()
        else {
            drafts[selected] = composer.text.toString()
            exchange("open")
            directory()
        }
    }

    private val poll = object : Runnable {
        override fun run() {
            exchange("poll")?.let { update(JSONObject(it)) }
            root.postDelayed(this, 150)
        }
    }

    override fun onStart() { super.onStart(); root.post(poll) }
    override fun onStop() { root.removeCallbacks(poll); super.onStop() }
    override fun onDestroy() { exchange("disconnect"); super.onDestroy() }

    private fun login(error: String = "") {
        root.removeAllViews()
        selected = ""
        sending = ""
        snapshot = JSONObject()
        val url = EditText(this).apply {
            hint = "Daemon URL or pairing link"
            inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_URI
            imeOptions = EditorInfo.IME_FLAG_NO_PERSONALIZED_LEARNING
            importantForAutofill = View.IMPORTANT_FOR_AUTOFILL_NO
            setText(lastEndpoint ?: prefs.getString("endpoint", "ws://10.0.2.2:6767/ws"))
        }
        endpointInput = url
        val password = EditText(this).apply {
            hint = "Password (optional)"
            inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_PASSWORD
        }
        val form = column().apply {
            addView(label("TPUI", 34f))
            addView(label("Paseo daemon", 18f, accent))
            addView(url)
            addView(password)
            addView(label("Scan or paste a pairing link. Use wss:// for remote direct connections.", 14f, muted))
            if (packageManager.hasSystemFeature(PackageManager.FEATURE_CAMERA_ANY)) {
                addView(button("Scan QR code") { scan() })
            }
            addView(button("Connect") {
                val endpoint = url.text.toString().trim()
                val details = exchange("connection_info", endpoint)
                if (details == null) {
                    url.error = "Enter a WebSocket URL or a valid Paseo pairing link"
                    return@button
                }
                val info = JSONObject(details)
                val connect = {
                    if (endpoint != lastEndpoint) drafts.clear()
                    lastEndpoint = endpoint
                    if (info.getBoolean("remember")) prefs.edit().putString("endpoint", endpoint).apply()
                    exchange("connect", endpoint, password.text.toString())
                    loginPending()
                }
                if (Build.VERSION.SDK_INT >= 37 && isLocal(info.getString("host")) &&
                    checkSelfPermission(Manifest.permission.ACCESS_LOCAL_NETWORK) != PackageManager.PERMISSION_GRANTED) {
                    afterPermission = connect
                    requestPermissions(arrayOf(Manifest.permission.ACCESS_LOCAL_NETWORK), 1)
                } else connect()
            })
            if (error.isNotEmpty()) addView(label(error, 16f, Color.rgb(255, 155, 145)))
        }
        root.addView(ScrollView(this).apply { addView(form) })
    }

    @Suppress("DEPRECATION")
    private fun scan() {
        val options = ScanOptions()
            .setDesiredBarcodeFormats(ScanOptions.QR_CODE)
            .setPrompt("Scan the Paseo daemon pairing QR code")
            .setBeepEnabled(false)
            .setOrientationLocked(false)
        startActivityForResult(options.createScanIntent(this), SCAN_REQUEST)
    }

    @Deprecated("Used by the embedded QR scanner")
    override fun onActivityResult(requestCode: Int, resultCode: Int, data: Intent?) {
        if (requestCode != SCAN_REQUEST) {
            super.onActivityResult(requestCode, resultCode, data)
            return
        }
        if (resultCode != RESULT_OK || data == null) return
        val link = ScanIntentResult.parseActivityResult(resultCode, data).contents ?: return
        endpointInput?.apply {
            setText(link)
            error = null
        }
    }

    private fun isLocal(host: String): Boolean {
        val address = host.lowercase().removeSurrounding("[", "]")
        return address.endsWith(".local") || address.endsWith(".lan") ||
            address.startsWith("10.") || address.startsWith("192.168.") ||
            (address.startsWith("172.") && address.split('.')[1].toIntOrNull() in 16..31) ||
            (address.contains(':') && listOf("fc", "fd", "fe80:").any { address.startsWith(it) })
    }

    override fun onRequestPermissionsResult(code: Int, permissions: Array<out String>, results: IntArray) {
        super.onRequestPermissionsResult(code, permissions, results)
        if (code == 1) {
            if (results.firstOrNull() == PackageManager.PERMISSION_GRANTED) afterPermission?.invoke()
            else login("Allow local network access to connect to this host.")
            afterPermission = null
        }
    }

    private fun loginPending() {
        endpointInput = null
        root.removeAllViews()
        root.addView(label("Connecting…", 24f))
        root.addView(button("Cancel") { exchange("disconnect"); login() })
    }

    private fun directory() {
        selected = ""
        root.removeAllViews()
        root.addView(row().apply {
            fill(label("Agents", 30f))
            addView(button("Disconnect") {
                exchange("disconnect")
                drafts.clear()
                query = ""
                login()
            })
        })
        root.addView(SearchView(this).apply {
            isIconified = false
            queryHint = "Search agents and projects"
            setQuery(this@MainActivity.query, false)
            clearFocus()
            setOnQueryTextListener(object : SearchView.OnQueryTextListener {
                override fun onQueryTextSubmit(text: String) = false
                override fun onQueryTextChange(text: String): Boolean {
                    this@MainActivity.query = text
                    showAgents()
                    return true
                }
            })
        })
        list = ListView(this)
        root.fill(list)
        showAgents()
    }

    private class Rows(val entries: List<JSONObject>, val render: (JSONObject) -> View) : BaseAdapter() {
        override fun getCount() = entries.size
        override fun getItem(index: Int) = entries[index]
        override fun getItemId(index: Int) = index.toLong()
        override fun getView(index: Int, recycled: View?, parent: ViewGroup) = render(entries[index])
    }

    private fun entries(key: String) = snapshot.getJSONArray(key).let { array ->
        List(array.length()) { array.getJSONObject(it) }
    }

    private fun showAgents() {
        val agents = entries("agents").filter {
            it.getString("title").contains(query, true) || it.getString("project").contains(query, true)
        }
        val first = list.firstVisiblePosition
        val offset = list.getChildAt(0)?.top ?: 0
        list.adapter = Rows(agents) { agent ->
            column().apply {
                setPadding(0, dp(10), 0, dp(10))
                addView(label(agent.getString("title"), 18f).apply { maxLines = 2 })
                addView(row().apply {
                    fill(label(agent.getString("project"), 14f, muted))
                    addView(label(agent.getString("status"), 14f, accent))
                })
            }
        }
        list.setSelectionFromTop(first, offset)
        list.setOnItemClickListener { _, _, position, _ -> conversation(agents[position]) }
        if (agents.isEmpty()) {
            list.adapter = ArrayAdapter(this, android.R.layout.simple_list_item_1, listOf("No matching agents"))
            list.onItemClickListener = null
        }
    }

    private fun conversation(agent: JSONObject) {
        selected = agent.getString("id")
        previousLines = ""
        root.removeAllViews()
        root.addView(row().apply {
            addView(button("‹ Agents") { back() })
            fill(label(agent.getString("title"), 18f).apply { maxLines = 2 })
        })
        list = ListView(this).apply { divider = null }
        root.fill(list)
        notice = label("Loading…", 14f, muted)
        root.addView(notice)
        composer = EditText(this).apply {
            hint = "Message"
            maxLines = 6
            setText(drafts[selected])
        }
        send = button("Send") {
            val text = composer.text.toString()
            if (text.isNotBlank()) {
                sending = selected
                exchange("send", selected, text)
                send.isEnabled = false
                composer.isEnabled = false
            }
        }
        send.isEnabled = false
        root.addView(row().apply { fill(composer); addView(send) })
        exchange("open", selected)
    }

    private fun update(next: JSONObject) {
        val old = snapshot
        snapshot = next
        val error = next.getString("error")
        if (!next.getBoolean("connected")) {
            if (selected.isNotEmpty()) drafts[selected] = composer.text.toString()
            login(error)
            return
        }
        if (next.getString("accepted") != old.optString("accepted")) {
            drafts.remove(sending)
            if (sending.isNotEmpty() && sending == selected) composer.text.clear()
            sending = ""
        } else if (error.isNotEmpty() && next.getString("pending").isEmpty()) sending = ""
        if (!old.optBoolean("connected")) directory()
        else if (selected.isEmpty()) showAgents()
        else if (next.getString("selected") == selected) {
            send.isEnabled = sending.isEmpty()
            composer.isEnabled = sending != selected
            val lines = entries("lines")
            notice.text = when {
                error.isNotEmpty() -> error
                next.getBoolean("loading") -> "Loading…"
                lines.isEmpty() -> "No messages yet"
                else -> ""
            }
            notice.visibility = if (notice.text.isEmpty()) View.GONE else View.VISIBLE
            val content = next.getJSONArray("lines").toString()
            if (content == previousLines) return
            previousLines = content
            val follow = !list.canScrollVertically(1)
            val first = list.firstVisiblePosition
            val offset = list.getChildAt(0)?.top ?: 0
            list.adapter = Rows(lines) { line ->
                column().apply {
                    val role = line.getString("role")
                    addView(label(role, 14f, if (role == "You") accent else muted))
                    addView(label(line.getString("text")).apply { setTextIsSelectable(true) })
                }
            }
            if (follow) list.post { list.setSelection(lines.lastIndex.coerceAtLeast(0)) }
            else list.setSelectionFromTop(first, offset)
        }
    }
}
