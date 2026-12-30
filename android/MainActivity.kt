package dev.dioxus.main;

// ─────────────────────────────────────────────────────────────────────────
// The Italian App: our own MainActivity (Dioxus.toml → android_main_activity).
//
// KEEP YOUR IMPORT LINE: the "import ….BuildConfig" below must be the one
// you copied from the generated MainActivity.kt (your exact app id).
// ─────────────────────────────────────────────────────────────────────────

import com.example.TheItalianApp.BuildConfig;
import android.annotation.SuppressLint
import android.app.Activity
import android.app.Notification
import android.content.pm.ActivityInfo
import android.media.MediaPlayer
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.graphics.Bitmap
import android.graphics.Color
import android.graphics.drawable.Icon
import android.media.AudioAttributes
import android.media.AudioFocusRequest
import android.media.AudioManager
import android.media.MediaMetadata
import android.media.session.MediaSession
import android.media.session.PlaybackState
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.text.InputType
import android.util.Base64
import android.util.Log
import android.net.Uri
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.view.WindowInsets
import android.view.inputmethod.EditorInfo
import android.view.inputmethod.InputMethodManager
import android.webkit.CookieManager
import android.webkit.JavascriptInterface
import android.webkit.WebChromeClient
import android.os.Message
import android.webkit.WebResourceRequest
import android.webkit.WebResourceResponse
import androidx.activity.ComponentActivity
import androidx.activity.OnBackPressedCallback
import android.webkit.WebView
import android.webkit.WebViewClient
import android.widget.EditText
import android.widget.FrameLayout
import android.widget.LinearLayout
import android.widget.SeekBar
import android.content.res.ColorStateList
import android.graphics.drawable.GradientDrawable
import android.widget.TextView
import android.widget.VideoView
import android.view.WindowInsetsController
import java.util.concurrent.ConcurrentLinkedQueue

typealias BuildConfig = BuildConfig;

class MainActivity : WryActivity()

/**
 * The bridge between Rust and Android's own APIs (android_bridge.rs).
 *
 * Music controls (step 2):
 *  - a media session: lock screen, notification buttons, earbuds,
 *    Bluetooth, the car and the watch all send play / pause / next /
 *    previous / seek here;
 *  - audio focus: when our song starts, other apps (YouTube…) pause; when
 *    another app or a call takes the sound, we pause (and resume after a
 *    short interruption);
 *  - headphones unplugged → pause.
 * Every button press becomes a short text command in a queue; Rust reads
 * the queue four times a second (music_player.rs) and does the work.
 */
object ItalianBridge {
    private const val TAG = "ItalianBridge"
    private const val CHANNEL = "music"
    private const val NOTE_ID = 7001
    private const val ACTION = "dev.dioxus.main.MUSIC"

    private val main = Handler(Looper.getMainLooper())
    private val commands = ConcurrentLinkedQueue<String>()
    private var session: MediaSession? = null
    private var receiver: BroadcastReceiver? = null
    private var focus: AudioFocusRequest? = null
    @Volatile private var pausedByFocus = false

    /**
     * The status bar (clock, battery) and the bottom bar are hidden: the app
     * takes the whole screen, like a game or a film. Swipe in from the top or
     * bottom edge and they show for a moment, then hide again.
     * Behind them (for that moment, and on phones that won't hide them) they
     * take the colour of the screen, with light or dark icons to match.
     * Rust sends the colour when the page's top colour changes (themes), and
     * again every few seconds, which also hides the bars again if another
     * app brought them back.
     */
    @JvmStatic
    fun setBars(ctx: Context, color: Int, lightIcons: Boolean) {
        val act = ctx as? Activity ?: return
        act.runOnUiThread {
            try {
                val w = act.window
                @Suppress("DEPRECATION")
                w.statusBarColor = color
                @Suppress("DEPRECATION")
                w.navigationBarColor = color
                // Android 15+ draws the bars over the window itself: colour that too
                w.decorView.setBackgroundColor(color)
                act.findViewById<View>(android.R.id.content)?.setBackgroundColor(color)
                if (Build.VERSION.SDK_INT >= 30) {
                    val light = android.view.WindowInsetsController.APPEARANCE_LIGHT_STATUS_BARS or
                        android.view.WindowInsetsController.APPEARANCE_LIGHT_NAVIGATION_BARS
                    w.insetsController?.let { c ->
                        c.setSystemBarsAppearance(if (lightIcons) 0 else light, light)
                        hideBars(act)
                    }
                }
            } catch (e: Throwable) {
                Log.e(TAG, "setBars", e)
            }
        }
    }

    /** Hide the status bar and bottom bar; a swipe from the edge shows them for a moment. */
    @JvmStatic
    fun hideBars(act: Activity) {
        if (Build.VERSION.SDK_INT < 30) return
        act.window.insetsController?.let { c ->
            c.systemBarsBehavior = android.view.WindowInsetsController.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
            c.hide(WindowInsets.Type.systemBars())
        }
    }

    /** Rust calls this to prove the bridge works. */
    @JvmStatic
    fun ping(): String = "Kotlin bridge OK · Android " + Build.VERSION.RELEASE +
        " (API " + Build.VERSION.SDK_INT + ")"

    /** The next button press, or null: "play", "pause", "next", "prev", "stop", "seek:<ms>". */
    @JvmStatic
    fun nextCommand(): String? = commands.poll()

    // ---------- the media session ----------

    private fun ensure(ctx: Context) {
        if (session != null) return
        val s = MediaSession(ctx, "ItalianMusic")
        s.setCallback(object : MediaSession.Callback() {
            override fun onPlay() { commands.add("play") }
            override fun onPause() { commands.add("pause") }
            override fun onSkipToNext() { commands.add("next") }
            override fun onSkipToPrevious() { commands.add("prev") }
            override fun onStop() { commands.add("stop") }
            override fun onSeekTo(pos: Long) { commands.add("seek:$pos") }
        }, main)
        session = s

        // notification buttons, and headphones being unplugged
        val r = object : BroadcastReceiver() {
            override fun onReceive(c: Context, i: Intent) {
                if (i.action == AudioManager.ACTION_AUDIO_BECOMING_NOISY) {
                    commands.add("pause")
                    return
                }
                i.getStringExtra("cmd")?.let { commands.add(it) }
            }
        }
        val filter = IntentFilter(ACTION)
        filter.addAction(AudioManager.ACTION_AUDIO_BECOMING_NOISY)
        if (Build.VERSION.SDK_INT >= 33) {
            ctx.registerReceiver(r, filter, Context.RECEIVER_NOT_EXPORTED)
        } else {
            ctx.registerReceiver(r, filter)
        }
        receiver = r
    }

    /** The song, where it is, and whether it plays: lock screen + notification. */
    @JvmStatic
    fun musicUpdate(ctx: Context, title: String, artist: String, durationMs: Long, positionMs: Long, playing: Boolean, hasNext: Boolean) {
        val app = ctx.applicationContext ?: ctx
        main.post {
            try {
                ensure(app)
                val s = session ?: return@post
                s.setMetadata(
                    MediaMetadata.Builder()
                        .putString(MediaMetadata.METADATA_KEY_TITLE, title)
                        .putString(MediaMetadata.METADATA_KEY_ARTIST, artist)
                        .putLong(MediaMetadata.METADATA_KEY_DURATION, durationMs)
                        .build()
                )
                var actions = PlaybackState.ACTION_PLAY or PlaybackState.ACTION_PAUSE or
                    PlaybackState.ACTION_PLAY_PAUSE or PlaybackState.ACTION_SEEK_TO or
                    PlaybackState.ACTION_SKIP_TO_PREVIOUS or PlaybackState.ACTION_STOP
                if (hasNext) actions = actions or PlaybackState.ACTION_SKIP_TO_NEXT
                s.setPlaybackState(
                    PlaybackState.Builder()
                        .setActions(actions)
                        .setState(
                            if (playing) PlaybackState.STATE_PLAYING else PlaybackState.STATE_PAUSED,
                            positionMs,
                            if (playing) 1f else 0f
                        )
                        .build()
                )
                s.isActive = true
                notifyNowPlaying(app, s, title, artist, playing, hasNext)
            } catch (e: Throwable) {
                Log.e(TAG, "musicUpdate", e)
            }
        }
    }

    /** The music stopped: notification and session away, sound released. */
    @JvmStatic
    fun musicStop(ctx: Context) {
        val app = ctx.applicationContext ?: ctx
        main.post {
            try {
                (app.getSystemService(Context.NOTIFICATION_SERVICE) as NotificationManager).cancel(NOTE_ID)
                session?.let {
                    it.isActive = false
                    it.release()
                }
                session = null
                receiver?.let {
                    try { app.unregisterReceiver(it) } catch (_: Throwable) {}
                }
                receiver = null
                focus?.let { (app.getSystemService(Context.AUDIO_SERVICE) as AudioManager).abandonAudioFocusRequest(it) }
                pausedByFocus = false
            } catch (e: Throwable) {
                Log.e(TAG, "musicStop", e)
            }
        }
    }

    // ---------- the notification with buttons ----------

    private fun button(ctx: Context, code: Int, cmd: String): PendingIntent =
        PendingIntent.getBroadcast(
            ctx, code,
            Intent(ACTION).setPackage(ctx.packageName).putExtra("cmd", cmd),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT
        )

    private fun action(ctx: Context, icon: Int, label: String, code: Int, cmd: String): Notification.Action =
        Notification.Action.Builder(Icon.createWithResource("android", icon), label, button(ctx, code, cmd)).build()

    private fun notifyNowPlaying(ctx: Context, s: MediaSession, title: String, artist: String, playing: Boolean, hasNext: Boolean) {
        val nm = ctx.getSystemService(Context.NOTIFICATION_SERVICE) as NotificationManager
        nm.createNotificationChannel(NotificationChannel(CHANNEL, "Music", NotificationManager.IMPORTANCE_LOW))
        val open = ctx.packageManager.getLaunchIntentForPackage(ctx.packageName)?.let {
            PendingIntent.getActivity(ctx, 0, it, PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)
        }
        val b = Notification.Builder(ctx, CHANNEL)
            .setSmallIcon(ctx.applicationInfo.icon)
            .setContentTitle(title)
            .setContentText(artist)
            .setOnlyAlertOnce(true)
            .setShowWhen(false)
            .setVisibility(Notification.VISIBILITY_PUBLIC)
            .setDeleteIntent(button(ctx, 4, "stop"))
            .addAction(action(ctx, android.R.drawable.ic_media_previous, "Previous", 1, "prev"))
            .addAction(
                if (playing) action(ctx, android.R.drawable.ic_media_pause, "Pause", 2, "pause")
                else action(ctx, android.R.drawable.ic_media_play, "Play", 2, "play")
            )
        if (hasNext) b.addAction(action(ctx, android.R.drawable.ic_media_next, "Next", 3, "next"))
        val compact = if (hasNext) intArrayOf(0, 1, 2) else intArrayOf(0, 1)
        b.setStyle(Notification.MediaStyle().setMediaSession(s.sessionToken).setShowActionsInCompactView(*compact))
        if (open != null) b.setContentIntent(open)
        nm.notify(NOTE_ID, b.build())
    }

    // ---------- audio focus ----------

    /** Ask for the sound: other apps pause. True if Android said yes. */
    @JvmStatic
    fun requestFocus(ctx: Context): Boolean {
        return try {
            val am = (ctx.applicationContext ?: ctx).getSystemService(Context.AUDIO_SERVICE) as AudioManager
            val req = focus ?: AudioFocusRequest.Builder(AudioManager.AUDIOFOCUS_GAIN)
                .setAudioAttributes(
                    AudioAttributes.Builder()
                        .setUsage(AudioAttributes.USAGE_MEDIA)
                        .setContentType(AudioAttributes.CONTENT_TYPE_MUSIC)
                        .build()
                )
                .setOnAudioFocusChangeListener({ change ->
                    when (change) {
                        AudioManager.AUDIOFOCUS_LOSS -> {
                            pausedByFocus = false
                            commands.add("pause")
                        }
                        AudioManager.AUDIOFOCUS_LOSS_TRANSIENT -> {
                            pausedByFocus = true
                            commands.add("pause")
                        }
                        AudioManager.AUDIOFOCUS_GAIN -> {
                            if (pausedByFocus) {
                                pausedByFocus = false
                                commands.add("play")
                            }
                        }
                        else -> {} // a short "duck" (a ping): Android lowers us by itself
                    }
                }, main)
                .build()
            focus = req
            am.requestAudioFocus(req) == AudioManager.AUDIOFOCUS_REQUEST_GRANTED
        } catch (e: Throwable) {
            Log.e(TAG, "requestFocus", e)
            false
        }
    }
}


/**
 * Stream (step 3): a real browser over the top part of the screen, and a
 * tap on the sound of the video playing in it, for listening along.
 *
 *  - The browser is Android's own WebView, laid over the app's page; the
 *    app's page below it shows the words as they're heard (stream.rs).
 *  - The tap: a small script in each page finds the <video>/<audio> that
 *    plays, copies its sound (captureStream → Web Audio at 16 kHz, mono) and
 *    hands it to Kotlin in quarter-second pieces. The video keeps playing
 *    out loud as normal. Rust takes the pieces and gives them to Whisper.
 *  - Protected (DRM) videos come through silent, and players inside another
 *    site's frame can't be reached yet: the page then says so.
 *  - Nothing is downloaded or saved: only the words Whisper writes down.
 *  - A site that asks "are you a robot?" is shown to you as it is: the app
 *    never answers those itself.
 * Events for Rust ("url:…", "title:…", "status:…", "time:cur,dur,playing",
 * "close") go into a queue that Rust reads four times a second.
 */
@SuppressLint("SetJavaScriptEnabled", "JavascriptInterface")
object ItalianBrowser {
    private const val TAG = "ItalianBrowser"
    private const val RATE = 16000
    /** at most two minutes of sound waits for Rust; older is dropped */
    private const val MAX_SAMPLES = RATE * 120
    private const val MAX_EVENTS = 400

    private val events = ConcurrentLinkedQueue<String>()
    private val audioLock = Any()
    private var audio = ShortArray(RATE * 8)
    private var audioLen = 0

    private var frame: FrameLayout? = null
    private var web: WebView? = null
    private var address: EditText? = null
    private var bigView: View? = null
    private var bigCallback: WebChromeClient.CustomViewCallback? = null
    private var shield: TextView? = null
    /** the height asked for, and whether it's taking the whole screen now */
    private var normalPercent = 70
    private var whole = false
    private var backCallback: OnBackPressedCallback? = null
    @Volatile private var blocked = 0

    // ---------- pop-ups and ads ----------
    //
    // Many video sites are full of pop-ups and ads that take over the page.
    // The browser here:
    //  - never opens pop-up windows (a link you tap that wants a new window
    //    opens here instead);
    //  - stops a page jumping to another site by itself, without your tap
    //    (the usual "you've won!" hijack);
    //  - doesn't load anything from well-known ad and pop-up servers;
    //  - the phone's back gesture goes back a page here (not out of Stream).
    // The shield in the bar counts what it stopped.

    /** Well-known ad, tracker and pop-up servers (and anything under them). */
    private val AD_HOSTS = setOf(
        "doubleclick.net", "googlesyndication.com", "googleadservices.com", "adservice.google.com",
        "google-analytics.com", "googletagservices.com", "amazon-adsystem.com", "adnxs.com",
        "taboola.com", "outbrain.com", "criteo.com", "criteo.net", "pubmatic.com", "rubiconproject.com",
        "openx.net", "casalemedia.com", "smartadserver.com", "adform.net", "teads.tv", "yieldmo.com",
        "popads.net", "popcash.net", "propellerads.com", "propellerclick.com", "onclickads.net",
        "onclickmax.com", "adsterra.com", "adsterratech.com", "exoclick.com", "exosrv.com",
        "juicyads.com", "trafficjunky.net", "hilltopads.net", "clickadu.com", "adcash.com",
        "admaven.com", "ad-maven.com", "mgid.com", "revcontent.com", "zedo.com", "a-ads.com",
        "popmyads.com", "clickaine.com", "richpush.co", "pushame.com", "monetag.com",
        "highperformanceformat.com", "profitablegatecpm.com", "realsrv.com", "tsyndicate.com",
        "bidgear.com", "adskeeper.com", "dolohen.com", "acint.net", "aclktrk.com",
    )

    // The full blocklist: Steven Black's unified hosts list (MIT licence), about
    // 100,000+ ad, tracker and pop-up servers, the same kind of list ad
    // blockers use. Downloaded by the phone the first time Stream opens and
    // again once a week, kept in the app's own files. Until it's there, the
    // short built-in list above is used.
    private const val LIST_URL = "https://raw.githubusercontent.com/StevenBlack/hosts/master/hosts"
    private const val LIST_FILE = "adblock-hosts.txt"
    private const val WEEK_MS = 7L * 24 * 60 * 60 * 1000
    @Volatile private var bigList: Set<String> = emptySet()
    @Volatile private var listLoading = false

    /** Load the saved list, and fetch a fresh one if it's missing or a week old. Off the main thread. */
    private fun loadList(ctx: Context) {
        if (listLoading) return
        listLoading = true
        val file = java.io.File(ctx.filesDir, LIST_FILE)
        Thread {
            try {
                if (bigList.isEmpty() && file.exists()) bigList = parseHosts(file.readText())
                val stale = !file.exists() || System.currentTimeMillis() - file.lastModified() > WEEK_MS
                if (stale) {
                    val conn = java.net.URL(LIST_URL).openConnection() as java.net.HttpURLConnection
                    conn.connectTimeout = 15000
                    conn.readTimeout = 30000
                    val text = conn.inputStream.bufferedReader().use { it.readText() }
                    val parsed = parseHosts(text)
                    if (parsed.size > 1000) {
                        file.writeText(text)
                        bigList = parsed
                    }
                }
                event("adlist:" + bigList.size)
            } catch (e: Throwable) {
                Log.w(TAG, "ad list: " + e.message)
            } finally {
                listLoading = false
            }
        }.start()
    }

    /** "0.0.0.0 ads.example.com" lines → the set of hosts. */
    private fun parseHosts(text: String): Set<String> {
        val out = HashSet<String>(200_000)
        for (line in text.lineSequence()) {
            if (!line.startsWith("0.0.0.0 ") && !line.startsWith("127.0.0.1 ")) continue
            val host = line.substringAfter(' ').substringBefore('#').trim().lowercase()
            if (host.isNotEmpty() && host != "0.0.0.0" && host != "localhost" && host.contains('.')) out.add(host)
        }
        return out
    }

    private fun isAd(host: String?): Boolean {
        val h = host?.lowercase()?.removePrefix("www.") ?: return false
        if (AD_HOSTS.any { h == it || h.endsWith(".$it") }) return true
        val list = bigList
        if (list.isEmpty()) return false
        // the host, and each domain above it: a.b.ads.com, b.ads.com, ads.com
        var d = h
        while (true) {
            if (list.contains(d)) return true
            val dot = d.indexOf('.')
            if (dot < 0 || d.indexOf('.', dot + 1) < 0) return false
            d = d.substring(dot + 1)
        }
    }

    // The page script that does what an ad blocker's "filters" do:
    //  - window.open does nothing (pop-ups and pop-unders);
    //  - an invisible layer laid over the page to catch your tap (the fake
    //    play button) is removed before your tap reaches it;
    //  - big boxes that cover the screen and aren't the video are removed;
    //  - well-known ad boxes are hidden.
    // No dollar signs in here: Kotlin would read them as its own.
    private const val SHIELD_JS = """
(function () {
  if (window.__italianShield) return;
  window.__italianShield = true;
  var blocked = function () { try { ItalianTap.blocked(); } catch (e) {} };
  try {
    var fake = { closed: false, close: function () {}, focus: function () {}, blur: function () {}, document: { write: function () {}, close: function () {} }, location: { href: '' } };
    window.open = function () { blocked(); return fake; };
  } catch (e) {}
  try {
    var css = document.createElement('style');
    css.textContent = '.adsbygoogle, ins.adsbygoogle, [id^="google_ads"], [id^="div-gpt-ad"], [class*="ad-banner"], [class*="adsbox"], [id*="taboola"], [class*="taboola"], [id*="outbrain"], [class*="outbrain"], iframe[src*="doubleclick"], iframe[src*="googlesyndication"], iframe[src*="adserver"], iframe[src*="/ads/"] { display: none !important; }';
    (document.head || document.documentElement).appendChild(css);
  } catch (e) {}
  function holdsVideo(el) { return el.tagName === 'VIDEO' || el.tagName === 'IFRAME' && !/ads|doubleclick|syndication/.test(el.src || '') || !!el.querySelector('video, iframe:not([src*="ads"])'); }
  function isCover(el) {
    if (!el || el === document.body || el === document.documentElement) return false;
    var st = getComputedStyle(el);
    if (st.position !== 'fixed' && st.position !== 'absolute') return false;
    var r = el.getBoundingClientRect();
    var big = r.width * r.height > window.innerWidth * window.innerHeight * 0.3;
    var z = parseInt(st.zIndex, 10) || 0;
    var see = parseFloat(st.opacity) < 0.1 || st.backgroundColor === 'rgba(0, 0, 0, 0)' && !el.textContent.trim() && !el.querySelector('img, svg, canvas');
    return big && (z >= 100 || see) && !holdsVideo(el);
  }
  // a tap that lands on an invisible or covering layer laid over the whole page
  // (ad layers sit right on the page body; a player's own layers sit inside the player)
  document.addEventListener('click', function (e) {
    var el = e.target;
    for (var i = 0; el && i < 6; i++, el = el.parentElement) {
      if (el.parentElement === document.body && isCover(el)) {
        e.preventDefault();
        e.stopImmediatePropagation();
        el.remove();
        blocked();
        return;
      }
      if (el.tagName === 'A' && el.target === '_blank') {
        var to = el.hostname || '';
        if (to && to !== location.hostname && to.split('.').slice(-2).join('.') !== location.hostname.split('.').slice(-2).join('.')) {
          e.preventDefault();
          e.stopImmediatePropagation();
          blocked();
          return;
        }
      }
    }
  }, true);
  // covering boxes that turn up later
  setInterval(function () {
    var all = document.querySelectorAll('body > div, body > a, body > iframe');
    for (var i = 0; i < all.length; i++) if (isCover(all[i])) { all[i].remove(); blocked(); }
  }, 1500);
})();
"""

    /** Did the listening script go into every frame (players inside frames too)? */
    @Volatile private var frameScripts = false

    /**
     * Run `js` at the start of every page and every frame in it, through
     * androidx.webkit if the app has it and the phone's WebView supports it.
     * (Looked up by name, so the app still builds without that library.)
     */
    private fun injectEverywhere(w: WebView, js: String): Boolean = try {
        val feature = Class.forName("androidx.webkit.WebViewFeature")
        val ok = feature.getMethod("isFeatureSupported", String::class.java).invoke(null, "DOCUMENT_START_SCRIPT") as Boolean
        if (ok) {
            val compat = Class.forName("androidx.webkit.WebViewCompat")
            compat.getMethod("addDocumentStartJavaScript", WebView::class.java, String::class.java, Set::class.java)
                .invoke(null, w, js, setOf("*"))
            true
        } else false
    } catch (e: Throwable) {
        Log.i(TAG, "frames: " + e.javaClass.simpleName)
        false
    }

    private fun shieldUp(view: WebView) {
        view.evaluateJavascript(SHIELD_JS, null)
    }

    /** "example.com" for "video.cdn.example.com" (close enough to tell sites apart). */
    private fun site(host: String?): String {
        val parts = (host ?: "").lowercase().split('.').filter { it.isNotEmpty() }
        return if (parts.size <= 2) parts.joinToString(".") else parts.takeLast(2).joinToString(".")
    }

    private fun countBlocked() {
        blocked += 1
        Handler(Looper.getMainLooper()).post { shield?.text = "🛡 $blocked" }
    }

    private fun event(e: String) {
        if (events.size < MAX_EVENTS) events.add(e)
    }

    /** Open (or move to) `url`, taking the top `percent` of the screen. "ok", or what went wrong. */
    @JvmStatic
    fun open(ctx: Context, url: String, percent: Int, hint: String): String {
        val act = ctx as? Activity ?: return "The app's screen wasn't found."
        act.runOnUiThread {
            try {
                show(act, url, percent, hint)
            } catch (e: Throwable) {
                Log.e(TAG, "open", e)
                event("status:failed")
            }
        }
        return "ok"
    }

    /** The sound heard since the last call (16 kHz, mono), or null. */
    @JvmStatic
    fun takeAudio(): ShortArray? = synchronized(audioLock) {
        if (audioLen == 0) null else audio.copyOf(audioLen).also { audioLen = 0 }
    }

    @JvmStatic
    fun nextEvent(): String? = events.poll()

    /** Run a little script in the page (pause or play the video). */
    @JvmStatic
    fun eval(js: String) {
        Handler(Looper.getMainLooper()).post { web?.evaluateJavascript(js, null) }
    }

    /** Close the browser and forget its sound. */
    @JvmStatic
    fun close(ctx: Context) {
        val act = ctx as? Activity ?: return
        act.runOnUiThread {
            try {
                leaveBig(act)
                backCallback?.remove()
                backCallback = null
                shield = null
                web?.let {
                    it.loadUrl("about:blank")
                    it.removeJavascriptInterface("ItalianTap")
                    it.destroy()
                }
                frame?.let { (it.parent as? ViewGroup)?.removeView(it) }
                web = null
                frame = null
                address = null
                synchronized(audioLock) { audioLen = 0 }
                events.clear()
            } catch (e: Throwable) {
                Log.e(TAG, "close", e)
            }
        }
    }

    // ---------- the view ----------

    private fun dp(act: Activity, v: Int) = (v * act.resources.displayMetrics.density).toInt()

    private fun show(act: Activity, url: String, percent: Int, hint: String) {
        val root = act.findViewById<ViewGroup>(android.R.id.content)
        normalPercent = percent.coerceIn(20, 100)
        whole = false
        val height = root.height * normalPercent / 100
        frame?.let { f ->
            f.layoutParams = (f.layoutParams as FrameLayout.LayoutParams).also { it.height = height }
            f.visibility = View.VISIBLE
            if (url.isNotBlank()) go(url)
            return
        }
        val top = if (Build.VERSION.SDK_INT >= 30) {
            root.rootWindowInsets?.getInsets(WindowInsets.Type.statusBars())?.top ?: 0
        } else 0

        val f = FrameLayout(act)
        f.setBackgroundColor(Color.BLACK)
        f.setPadding(0, top, 0, 0)
        val column = LinearLayout(act)
        column.orientation = LinearLayout.VERTICAL
        val bar = LinearLayout(act)
        bar.orientation = LinearLayout.HORIZONTAL
        bar.gravity = Gravity.CENTER_VERTICAL
        bar.setBackgroundColor(Color.rgb(24, 22, 36))

        val w = WebView(act)
        fun button(label: String, onTap: () -> Unit): TextView {
            val b = TextView(act)
            b.text = label
            b.setTextColor(Color.WHITE)
            b.textSize = 20f
            b.gravity = Gravity.CENTER
            b.setPadding(dp(act, 14), 0, dp(act, 14), 0)
            b.setOnClickListener { onTap() }
            return b
        }
        val addr = EditText(act)
        addr.setSingleLine()
        addr.textSize = 14f
        addr.setTextColor(Color.WHITE)
        addr.setHintTextColor(Color.GRAY)
        addr.hint = hint
        addr.background = null
        addr.imeOptions = EditorInfo.IME_ACTION_GO
        addr.inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_URI
        addr.setOnEditorActionListener { v, _, _ ->
            go(v.text.toString())
            (act.getSystemService(Context.INPUT_METHOD_SERVICE) as InputMethodManager).hideSoftInputFromWindow(v.windowToken, 0)
            v.clearFocus()
            true
        }
        bar.addView(button("‹") { if (w.canGoBack()) w.goBack() })
        bar.addView(addr, LinearLayout.LayoutParams(0, dp(act, 44), 1f))
        bar.addView(button("↻") { w.reload() })
        // bigger and back: the whole screen, or the usual part of it
        bar.addView(button("⤢") { resize(act, !whole) })
        val sh = TextView(act)
        sh.setTextColor(Color.rgb(134, 239, 172))
        sh.textSize = 12f
        sh.setPadding(dp(act, 6), 0, dp(act, 6), 0)
        sh.text = "🛡"
        bar.addView(sh)
        bar.addView(button("✕") { event("close") })
        column.addView(bar, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, dp(act, 44)))
        column.addView(w, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, 0, 1f))
        f.addView(column, FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT))

        setUp(act, w)
        loadList(act.applicationContext)
        root.addView(f, FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, height, Gravity.TOP))
        frame = f
        web = w
        address = addr
        shield = sh
        blocked = 0
        // the phone's back gesture: back a page in the browser; at the first page, leave Stream
        (act as? ComponentActivity)?.let { ca ->
            val cb = object : OnBackPressedCallback(true) {
                override fun handleOnBackPressed() {
                    when {
                        bigView != null -> leaveBig(act)
                        web?.canGoBack() == true -> web?.goBack()
                        else -> event("close")
                    }
                }
            }
            ca.onBackPressedDispatcher.addCallback(cb)
            backCallback = cb
        }
        go(url)
    }

    /** Take the whole screen (true) or the usual part of it; tell Rust, so the page below matches. */
    private fun resize(act: Activity, toWhole: Boolean) {
        val f = frame ?: return
        val root = act.findViewById<ViewGroup>(android.R.id.content)
        whole = toWhole
        val p = if (toWhole) 100 else normalPercent
        f.layoutParams = (f.layoutParams as FrameLayout.LayoutParams).also { it.height = root.height * p / 100 }
        event("size:$p")
    }

    /** A web address, or words to search for. */
    private fun go(text: String) {
        val t = text.trim()
        if (t.isEmpty()) return
        val url = when {
            t.startsWith("http://") || t.startsWith("https://") -> t
            !t.contains(' ') && t.contains('.') -> "https://$t"
            else -> "https://www.google.com/search?hl=it&q=" + Uri.encode(t)
        }
        web?.loadUrl(url)
    }

    private fun setAddress(url: String) {
        val a = address ?: return
        if (!a.hasFocus()) a.setText(url)
    }

    private fun setUp(act: Activity, w: WebView) {
        val s = w.settings
        s.javaScriptEnabled = true
        s.domStorageEnabled = true
        s.mediaPlaybackRequiresUserGesture = false
        s.useWideViewPort = true
        s.loadWithOverviewMode = true
        // pinch to zoom, without the old +/- buttons
        s.builtInZoomControls = true
        s.displayZoomControls = false
        s.setSupportZoom(true)
        // pop-up windows: asked for through onCreateWindow below, which never opens one
        s.setSupportMultipleWindows(true)
        s.javaScriptCanOpenWindowsAutomatically = false
        CookieManager.getInstance().setAcceptThirdPartyCookies(w, true)
        w.addJavascriptInterface(Tap, "ItalianTap")
        // the listening script in every frame too (players inside another
        // site's frame), where this phone's WebView allows it
        frameScripts = injectEverywhere(w, TAP_JS)
        w.webViewClient = object : WebViewClient() {
            override fun shouldOverrideUrlLoading(view: WebView, request: WebResourceRequest): Boolean {
                // web pages stay here; links that would open another app don't open
                val scheme = request.url.scheme ?: return true
                if (scheme != "http" && scheme != "https") {
                    countBlocked()
                    return true
                }
                if (isAd(request.url.host)) {
                    countBlocked()
                    return true
                }
                // the page jumping to another site by itself, without your tap: an ad hijack
                val here = Uri.parse(view.url ?: "").host
                if (request.isForMainFrame && !request.hasGesture() && !request.isRedirect &&
                    here != null && site(here) != site(request.url.host)
                ) {
                    countBlocked()
                    return true
                }
                return false
            }
            override fun shouldInterceptRequest(view: WebView, request: WebResourceRequest): WebResourceResponse? {
                // nothing from ad servers
                if (isAd(request.url.host)) {
                    countBlocked()
                    return WebResourceResponse("text/plain", "utf-8", java.io.ByteArrayInputStream(ByteArray(0)))
                }
                return null
            }
            override fun onPageStarted(view: WebView, url: String, favicon: Bitmap?) {
                setAddress(url)
                event("url:$url")
                shieldUp(view)
            }
            override fun doUpdateVisitedHistory(view: WebView, url: String, isReload: Boolean) {
                // sites that change page without loading a new one
                setAddress(url)
                event("url:$url")
            }
            override fun onPageFinished(view: WebView, url: String) {
                shieldUp(view)
                view.evaluateJavascript(TAP_JS, null)
                event("title:" + (view.title ?: ""))
            }
        }
        w.webChromeClient = object : WebChromeClient() {
            override fun onReceivedTitle(view: WebView, title: String?) {
                event("title:" + (title ?: ""))
            }
            override fun onProgressChanged(view: WebView, newProgress: Int) {
                // pages that show their video before they finish loading
                if (newProgress >= 10) shieldUp(view)
                if (newProgress >= 60) view.evaluateJavascript(TAP_JS, null)
            }
            // a page asking for a new window: never a pop-up. A link you tapped opens here instead.
            override fun onCreateWindow(view: WebView, isDialog: Boolean, isUserGesture: Boolean, resultMsg: Message?): Boolean {
                val hit = view.hitTestResult
                val link = hit.extra
                // only a link you tapped that stays on the same site; anything else is a pop-up
                val sameSite = link != null && site(Uri.parse(link).host) == site(Uri.parse(view.url ?: "").host)
                val tappedLink = isUserGesture && link != null && link.startsWith("http") && sameSite &&
                    (hit.type == WebView.HitTestResult.SRC_ANCHOR_TYPE || hit.type == WebView.HitTestResult.SRC_IMAGE_ANCHOR_TYPE)
                if (tappedLink && !isAd(Uri.parse(link).host)) {
                    view.loadUrl(link!!)
                } else {
                    countBlocked()
                }
                return false
            }
            // a video's own full-screen button
            override fun onShowCustomView(view: View, callback: CustomViewCallback) {
                leaveBig(act)
                val root = act.findViewById<ViewGroup>(android.R.id.content)
                view.setBackgroundColor(Color.BLACK)
                root.addView(view, FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT))
                bigView = view
                bigCallback = callback
            }
            override fun onHideCustomView() {
                leaveBig(act)
            }
        }
    }

    private fun leaveBig(act: Activity) {
        bigView?.let { (it.parent as? ViewGroup)?.removeView(it) }
        bigView = null
        bigCallback?.let { try { it.onCustomViewHidden() } catch (_: Throwable) {} }
        bigCallback = null
    }

    // ---------- what the page's script hands over ----------

    object Tap {
        /** a quarter second of sound: 16-bit little-endian, base64 */
        @JavascriptInterface
        fun pcm(b64: String) {
            val bytes = try { Base64.decode(b64, Base64.DEFAULT) } catch (_: Throwable) { return }
            val n = bytes.size / 2
            if (n == 0) return
            synchronized(audioLock) {
                if (audioLen + n > audio.size) {
                    val bigger = maxOf(audio.size * 2, audioLen + n).coerceAtMost(MAX_SAMPLES + n)
                    audio = audio.copyOf(bigger)
                }
                for (i in 0 until n) {
                    audio[audioLen + i] = ((bytes[2 * i].toInt() and 0xff) or (bytes[2 * i + 1].toInt() shl 8)).toShort()
                }
                audioLen += n
                if (audioLen > MAX_SAMPLES) {
                    val drop = audioLen - MAX_SAMPLES
                    System.arraycopy(audio, drop, audio, 0, MAX_SAMPLES)
                    audioLen = MAX_SAMPLES
                }
            }
        }

        /** the page script stopped a pop-up or a covering layer: count it on the shield */
        @JavascriptInterface
        fun blocked() {
            countBlocked()
        }

        /** the address of the player frame the video plays in (top page only) */
        @JavascriptInterface
        fun frame(src: String) {
            if (src.startsWith("http")) event("frame:" + src.take(2000))
        }

        /** listening, playing, paused, silent, blocked, novideo, inframe */
        @JavascriptInterface
        fun status(s: String) {
            event("status:" + s.take(20))
        }

        /** where the video is: seconds, its length (-1 = unknown or live), playing */
        @JavascriptInterface
        fun time(current: Double, duration: Double, playing: Boolean) {
            event("time:" + current + "," + duration + "," + (if (playing) 1 else 0))
        }
    }

    // No dollar signs in here: Kotlin would read them as its own.
    private const val TAP_JS = """
(function () {
  if (window.__italianTap) return;
  window.__italianTap = true;
  var ctx = null, proc = null, current = null, source = null, lastLoud = 0, since = 0;
  function context() {
    if (ctx) return ctx;
    ctx = new (window.AudioContext || window.webkitAudioContext)({ sampleRate: 16000 });
    proc = ctx.createScriptProcessor(4096, 1, 1);
    proc.onaudioprocess = function (e) {
      var out = e.outputBuffer.getChannelData(0);
      for (var o = 0; o < out.length; o++) out[o] = 0;
      if (!current || current.paused) return;
      var d = e.inputBuffer.getChannelData(0), n = d.length, b = new Int16Array(n), loud = 0;
      for (var i = 0; i < n; i++) {
        var s = d[i] > 1 ? 1 : (d[i] < -1 ? -1 : d[i]);
        b[i] = s * 32767;
        loud += s * s;
      }
      if (loud / n > 1e-7) lastLoud = Date.now();
      var u = new Uint8Array(b.buffer), str = '';
      for (var j = 0; j < u.length; j += 4096) str += String.fromCharCode.apply(null, u.subarray(j, j + 4096));
      ItalianTap.pcm(btoa(str));
    };
    proc.connect(ctx.destination);
    return ctx;
  }
  function attach(m) {
    try {
      var c = context();
      var stream = m.captureStream ? m.captureStream() : null;
      if (!stream || stream.getAudioTracks().length === 0) return false;
      if (source) { try { source.disconnect(); } catch (e) {} }
      source = c.createMediaStreamSource(stream);
      source.connect(proc);
      current = m;
      since = Date.now();
      lastLoud = Date.now();
      c.resume();
      ItalianTap.status('listening');
      return true;
    } catch (e) {
      ItalianTap.status('blocked');
      return false;
    }
  }
  function watch(m) {
    if (m.__italianSeen) return;
    m.__italianSeen = true;
    m.addEventListener('playing', function () {
      if (current !== m || !source) attach(m); else if (ctx) ctx.resume();
      ItalianTap.status('playing');
    });
    m.addEventListener('pause', function () { if (current === m) ItalianTap.status('paused'); });
    m.addEventListener('loadstart', function () { if (current === m) current = null; });
  }
  function scan() {
    var all = document.querySelectorAll('video, audio');
    for (var i = 0; i < all.length; i++) watch(all[i]);
    var m = current;
    if (!m || m.paused) {
      for (var k = 0; k < all.length; k++) if (!all[k].paused) { m = all[k]; break; }
    }
    if (m && !m.paused && m !== current) attach(m);
    if (m) ItalianTap.time(m.currentTime || 0, isFinite(m.duration) ? m.duration : -1, !m.paused);
    else if (window.top === window) {
      // nothing playable here: is the video inside another site's player (a frame)?
      var frames = document.querySelectorAll('iframe');
      var best = null, area = 0;
      for (var f = 0; f < frames.length; f++) {
        var r = frames[f].getBoundingClientRect(), a = r.width * r.height;
        var src = frames[f].src || '';
        if (a > area && a > 40000 && /^https?:/.test(src) && !/ads|doubleclick|syndication|recaptcha|captcha/.test(src)) { best = src; area = a; }
      }
      if (best) { ItalianTap.frame(best); ItalianTap.status('inframe'); }
      else ItalianTap.status('novideo');
    }
    if (current && !current.paused && Date.now() - since > 12000 && Date.now() - lastLoud > 12000) ItalianTap.status('silent');
  }
  scan();
  setInterval(scan, 1000);
})();
"""
}


/**
 * Your own video files in Android's own player (step 4).
 *
 * The page's web player can't open many MKV files (and no AC3/DTS sound);
 * Android's player reads Matroska and uses the phone's own decoders, the
 * same ones the Files app uses. It sits over the top part of the screen;
 * the app's page below has the words. Subtitles are drawn on the picture,
 * so they stay in full screen. Full screen turns sideways for wide videos.
 * Rust asks where the video is ("state") four times a second.
 */
object ItalianVideo {
    private const val TAG = "ItalianVideo"
    private val events = ConcurrentLinkedQueue<String>()

    private var frame: FrameLayout? = null
    private var view: VideoView? = null
    private var subtitle: TextView? = null
    /** our own controls: play/pause, time, a slim purple seek line (the stock bar was a heavy dark block) */
    private var controls: LinearLayout? = null
    private var playBtn: TextView? = null
    private var timeText: TextView? = null
    private var seek: SeekBar? = null
    private var dragging = false
    private var lastTouch = 0L
    private val ticker = Handler(Looper.getMainLooper())
    private var normalHeight = 0
    private var full = false
    @Volatile private var lastPos = 0
    @Volatile private var lastDur = 0
    @Volatile private var playing = false
    @Volatile private var ready = false

    private fun dp(act: Activity, v: Int) = (v * act.resources.displayMetrics.density).toInt()

    /** Open `path` over the top `percent` of the screen, from `startMs`. "ok", or what went wrong. */
    @JvmStatic
    fun open(ctx: Context, path: String, percent: Int, startMs: Int): String {
        val act = ctx as? Activity ?: return "The app's screen wasn't found."
        if (!java.io.File(path).canRead()) return "The app can't read this file. Is it still on the phone?"
        act.runOnUiThread {
            try {
                show(act, path, percent, startMs)
            } catch (e: Throwable) {
                Log.e(TAG, "open", e)
                events.add("error:open")
            }
        }
        return "ok"
    }

    private fun show(act: Activity, path: String, percent: Int, startMs: Int) {
        close(act)
        val root = act.findViewById<ViewGroup>(android.R.id.content)
        val height = root.height * percent.coerceIn(20, 100) / 100
        val top = if (Build.VERSION.SDK_INT >= 30) {
            root.rootWindowInsets?.getInsets(WindowInsets.Type.statusBars())?.top ?: 0
        } else 0

        val f = FrameLayout(act)
        f.setBackgroundColor(Color.BLACK)
        f.setPadding(0, top, 0, 0)
        val v = VideoView(act)
        f.addView(v, FrameLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT, Gravity.CENTER))

        val sub = TextView(act)
        sub.setTextColor(Color.WHITE)
        sub.textSize = 17f
        sub.gravity = Gravity.CENTER
        sub.setShadowLayer(6f, 0f, 2f, Color.BLACK)
        sub.setPadding(dp(act, 12), dp(act, 2), dp(act, 12), dp(act, 2))
        f.addView(sub, FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT, Gravity.BOTTOM).also {
            it.bottomMargin = dp(act, 52) // above the controls
        })

        val big = TextView(act)
        big.text = "⛶"
        big.setTextColor(Color.WHITE)
        big.textSize = 22f
        big.setPadding(dp(act, 14), dp(act, 6), dp(act, 14), dp(act, 6))
        big.setOnClickListener { setFull(act, !full) }
        f.addView(big, FrameLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT, Gravity.TOP or Gravity.END))

        // the controls: a light fade at the bottom, not a dark block
        val bar = LinearLayout(act)
        bar.orientation = LinearLayout.HORIZONTAL
        bar.gravity = Gravity.CENTER_VERTICAL
        bar.setPadding(dp(act, 6), dp(act, 14), dp(act, 12), dp(act, 6))
        bar.background = GradientDrawable(GradientDrawable.Orientation.TOP_BOTTOM, intArrayOf(0x00000000, 0x40000000))
        val pb = TextView(act)
        pb.text = "⏸"
        pb.setTextColor(Color.WHITE)
        pb.textSize = 22f
        pb.setPadding(dp(act, 10), 0, dp(act, 10), 0)
        pb.setShadowLayer(4f, 0f, 1f, Color.BLACK)
        pb.setOnClickListener {
            lastTouch = System.currentTimeMillis()
            if (v.isPlaying) { v.pause(); playing = false } else { v.start(); playing = true }
            refreshControls()
        }
        val sb = SeekBar(act)
        val purple = Color.rgb(168, 85, 247)
        sb.progressTintList = ColorStateList.valueOf(purple)
        sb.progressBackgroundTintList = ColorStateList.valueOf(Color.argb(110, 255, 255, 255))
        sb.thumbTintList = ColorStateList.valueOf(Color.WHITE)
        sb.max = 1000
        sb.setOnSeekBarChangeListener(object : SeekBar.OnSeekBarChangeListener {
            override fun onProgressChanged(bar: SeekBar, p: Int, fromUser: Boolean) {
                if (fromUser && lastDur > 0) timeText?.text = clock(lastDur.toLong() * p / 1000) + " / " + clock(lastDur.toLong())
            }
            override fun onStartTrackingTouch(bar: SeekBar) { dragging = true; lastTouch = System.currentTimeMillis() }
            override fun onStopTrackingTouch(bar: SeekBar) {
                dragging = false
                lastTouch = System.currentTimeMillis()
                if (lastDur > 0) v.seekTo((lastDur.toLong() * bar.progress / 1000).toInt())
            }
        })
        val tt = TextView(act)
        tt.setTextColor(Color.WHITE)
        tt.textSize = 12f
        tt.setShadowLayer(4f, 0f, 1f, Color.BLACK)
        tt.setPadding(dp(act, 4), 0, 0, 0)
        bar.addView(pb)
        bar.addView(sb, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
        bar.addView(tt)
        f.addView(bar, FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT, Gravity.BOTTOM))
        // tap the picture: show or hide the controls
        f.setOnClickListener {
            lastTouch = System.currentTimeMillis()
            bar.animate().alpha(if (bar.alpha > 0.5f) 0f else 1f).setDuration(200).start()
        }

        v.setOnPreparedListener { mp: MediaPlayer ->
            ready = true
            lastDur = mp.duration
            if (startMs > 0 && startMs < mp.duration - 3000) mp.seekTo(startMs)
            v.start()
            playing = true
            lastTouch = System.currentTimeMillis()
            refreshControls()
        }
        v.setOnCompletionListener {
            playing = false
            events.add("ended")
        }
        v.setOnErrorListener { _, what, extra ->
            playing = false
            events.add("error:$what,$extra")
            true // we say it on the page; no Android pop-up
        }
        v.setVideoPath(path)

        root.addView(f, FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, height, Gravity.TOP))
        frame = f
        view = v
        subtitle = sub
        controls = bar
        playBtn = pb
        timeText = tt
        seek = sb
        tick()
        normalHeight = height
        full = false
        ready = false
        lastPos = startMs
    }

    private fun clock(ms: Long): String {
        val s = (ms / 1000).coerceAtLeast(0)
        return if (s >= 3600) String.format("%d:%02d:%02d", s / 3600, (s / 60) % 60, s % 60) else String.format("%d:%02d", s / 60, s % 60)
    }

    /** The play button, the seek line and the time, from where the video is. */
    private fun refreshControls() {
        val v = view ?: return
        if (!ready) return
        val pos = try { v.currentPosition } catch (_: Throwable) { 0 }
        val dur = try { v.duration } catch (_: Throwable) { 0 }
        if (dur > 0) lastDur = dur
        playBtn?.text = if (v.isPlaying) "⏸" else "▶"
        if (!dragging && dur > 0) {
            seek?.progress = (pos.toLong() * 1000 / dur).toInt()
            timeText?.text = clock(pos.toLong()) + " / " + clock(dur.toLong())
        }
    }

    /** Twice a second: keep the controls current, and fade them out after 3 s untouched while playing. */
    private fun tick() {
        ticker.postDelayed({
            if (frame == null) return@postDelayed
            refreshControls()
            val bar = controls
            if (bar != null && bar.alpha > 0.5f && view?.isPlaying == true && !dragging &&
                System.currentTimeMillis() - lastTouch > 3000
            ) {
                bar.animate().alpha(0f).setDuration(300).start()
            }
            tick()
        }, 500)
    }

    private fun setFull(act: Activity, on: Boolean) {
        val f = frame ?: return
        full = on
        f.layoutParams = (f.layoutParams as FrameLayout.LayoutParams).also {
            it.height = if (on) ViewGroup.LayoutParams.MATCH_PARENT else normalHeight
        }
        val v = view
        val wide = v != null && ready && try {
            // the picture's own shape decides which way to turn
            v.width >= v.height
        } catch (_: Throwable) { true }
        act.requestedOrientation = if (on && wide) ActivityInfo.SCREEN_ORIENTATION_SENSOR_LANDSCAPE else ActivityInfo.SCREEN_ORIENTATION_UNSPECIFIED
        if (Build.VERSION.SDK_INT >= 30) {
            act.window.insetsController?.let { c ->
                if (on) {
                    c.hide(WindowInsets.Type.systemBars())
                    c.systemBarsBehavior = WindowInsetsController.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
                } else {
                    // the whole app runs without bars (ItalianBridge.hideBars)
                    ItalianBridge.hideBars(act)
                }
            }
        }
        events.add(if (on) "full:1" else "full:0")
    }

    /** "position ms,length ms,playing (1/0)" */
    @JvmStatic
    fun state(): String {
        Handler(Looper.getMainLooper()).post {
            val v = view ?: return@post
            if (ready) {
                try {
                    lastPos = v.currentPosition
                    lastDur = v.duration
                    playing = v.isPlaying
                } catch (_: Throwable) {}
            }
        }
        return "$lastPos,$lastDur," + (if (playing) 1 else 0)
    }

    @JvmStatic
    fun nextEvent(): String? = events.poll()

    @JvmStatic
    fun play() {
        Handler(Looper.getMainLooper()).post { view?.start(); playing = true }
    }

    @JvmStatic
    fun pause() {
        Handler(Looper.getMainLooper()).post { view?.pause(); playing = false }
    }

    @JvmStatic
    fun seek(ms: Int) {
        Handler(Looper.getMainLooper()).post { view?.seekTo(ms) }
    }

    /** The subtitle line on the picture ("" for none). */
    @JvmStatic
    fun subtitle(text: String) {
        Handler(Looper.getMainLooper()).post { subtitle?.text = text }
    }

    /** Leave full screen (for the watch-time panel). */
    @JvmStatic
    fun leaveFull(ctx: Context) {
        val act = ctx as? Activity ?: return
        act.runOnUiThread { if (full) setFull(act, false) }
    }

    @JvmStatic
    fun closeVideo(ctx: Context) {
        val act = ctx as? Activity ?: return
        act.runOnUiThread { close(act) }
    }

    private fun close(act: Activity) {
        try {
            if (full) setFull(act, false)
            ticker.removeCallbacksAndMessages(null)
            view?.stopPlayback()
            frame?.let { (it.parent as? ViewGroup)?.removeView(it) }
        } catch (e: Throwable) {
            Log.e(TAG, "close", e)
        }
        frame = null
        view = null
        subtitle = null
        controls = null
        playBtn = null
        timeText = null
        seek = null
        ready = false
        playing = false
        events.clear()
    }
}
