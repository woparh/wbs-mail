package ru.wopblockstudio.mail

import android.Manifest
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.graphics.BitmapFactory
import android.graphics.Color
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.provider.OpenableColumns
import android.provider.Settings
import android.util.Base64
import android.view.View
import android.webkit.JavascriptInterface
import android.webkit.WebView
import android.widget.RemoteViews
import androidx.activity.SystemBarStyle
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.contract.ActivityResultContracts
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import androidx.core.content.ContextCompat
import androidx.core.view.ViewCompat
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import org.json.JSONArray
import org.json.JSONObject
import java.io.ByteArrayOutputStream
import kotlin.math.roundToInt

class MainActivity : TauriActivity() {
  private var webView: WebView? = null
  private var lastImeCssPixels = -1

  /** Payload of a tapped WBS Mail notification not yet consumed by the web UI. */
  @Volatile private var pendingNotificationTap: String? = null

  private val notificationPermissionLauncher =
    registerForActivityResult(ActivityResultContracts.RequestPermission()) { granted ->
      emitNotificationPermission(granted)
    }

  /** System document picker for compose attachments (multiple files, any MIME type). */
  private val filePickerLauncher =
    registerForActivityResult(ActivityResultContracts.OpenMultipleDocuments()) { uris ->
      handlePickedFiles(uris)
    }

  override fun onCreate(savedInstanceState: Bundle?) {
    // Full-screen edge-to-edge WebView. WBS Mail opens in the dark theme, so transient
    // system bars use light icons; the UI calls WBSAndroid.setDark(false) for the light theme.
    enableEdgeToEdge(
      statusBarStyle = SystemBarStyle.dark(Color.TRANSPARENT),
      navigationBarStyle = SystemBarStyle.dark(Color.TRANSPARENT),
    )
    super.onCreate(savedInstanceState)
    createNotificationChannel()
    handleNotificationIntent(intent)
    applyImmersiveMode()
  }

  override fun onResume() {
    super.onResume()
    applyImmersiveMode()
  }

  override fun onNewIntent(intent: Intent) {
    super.onNewIntent(intent)
    setIntent(intent)
    handleNotificationIntent(intent)
  }

  override fun onWindowFocusChanged(hasFocus: Boolean) {
    super.onWindowFocusChanged(hasFocus)
    if (hasFocus) applyImmersiveMode()
  }

  /**
   * Hides the status and navigation bars so the mail UI owns the whole display.
   * Swiping from the top edge reveals the system bars and lets the notification shade be pulled
   * down (transient bars), after which the app returns to full screen on its own.
   */
  private fun applyImmersiveMode() {
    WindowCompat.getInsetsController(window, window.decorView).apply {
      systemBarsBehavior = WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
      hide(WindowInsetsCompat.Type.systemBars())
    }
  }

  override fun onWebViewCreate(webView: WebView) {
    super.onWebViewCreate(webView)
    this.webView = webView
    webView.addJavascriptInterface(ThemeBridge(), "WBSAndroid")

    // Android 15 draws the app behind the keyboard; the WebView viewport does not shrink.
    // Report the IME inset to the UI so the compose sheet can move above the keyboard.
    val content = findViewById<View>(android.R.id.content)
    ViewCompat.setOnApplyWindowInsetsListener(content) { _, insets ->
      val density = resources.displayMetrics.density
      val imePx = insets.getInsets(WindowInsetsCompat.Type.ime()).bottom
      val cssPixels = (imePx / density).roundToInt()
      if (cssPixels != lastImeCssPixels) {
        lastImeCssPixels = cssPixels
        webView.post {
          webView.evaluateJavascript(
            "window.__wbsKeyboardInset && window.__wbsKeyboardInset($cssPixels)",
            null,
          )
        }
      }
      insets
    }
    ViewCompat.requestApplyInsets(content)
  }

  // ----- Notification tap handling -----

  private fun handleNotificationIntent(intent: Intent?) {
    val extras = intent?.extras ?: return
    if (!extras.containsKey(EXTRA_MESSAGE_ID)) return
    // Consume the extra so that activity recreation does not replay the tap.
    val messageId = extras.getLong(EXTRA_MESSAGE_ID, -1L)
    val mailboxId = extras.getString(EXTRA_MAILBOX_ID) ?: ""
    intent.removeExtra(EXTRA_MESSAGE_ID)
    intent.removeExtra(EXTRA_MAILBOX_ID)
    if (messageId <= 0) return
    // Cancel explicitly: a tap on the "Открыть письмо" action does not trigger AUTO_CANCEL,
    // and the letter is being opened (and marked read) right now, so the unread card is stale.
    try {
      NotificationManagerCompat.from(this).cancel(messageId.toInt())
    } catch (_: SecurityException) {
      // Notification access was revoked in the meantime: nothing to cancel.
    }
    val payload = JSONObject()
      .put("message_id", messageId)
      .put("mailbox_id", mailboxId)
      .toString()
    synchronized(this) { pendingNotificationTap = payload }
    // A live tap (onNewIntent) reaches an already loaded WebView. On cold start the WebView is
    // not created yet; the UI picks the payload up through consumePendingNotificationTap().
    val quoted = JSONObject.quote(payload)
    runOnUiThread {
      webView?.evaluateJavascript(
        "window.__wbsNotificationTap && window.__wbsNotificationTap($quoted)",
        null,
      )
    }
  }

  // ----- Attachments: system document picker -----

  /**
   * Reads the picked documents on a worker thread and hands base64 payloads to the web UI
   * through window.__wbsFilesPicked. Limits match the Rust side: 25 MB per file, 50 MB total.
   */
  private fun handlePickedFiles(uris: List<Uri>) {
    if (uris.isEmpty()) return
    Thread {
      val items = JSONArray()
      val errors = JSONArray()
      var total = 0L
      if (uris.size > MAX_FILES) {
        errors.put("Можно прикрепить не больше $MAX_FILES файлов.")
      }
      for (uri in uris.take(MAX_FILES)) {
        try {
          var name = "файл"
          contentResolver.query(
            uri,
            arrayOf(OpenableColumns.DISPLAY_NAME, OpenableColumns.SIZE),
            null,
            null,
            null,
          )?.use { cursor ->
            if (cursor.moveToFirst()) {
              val nameIndex = cursor.getColumnIndex(OpenableColumns.DISPLAY_NAME)
              if (nameIndex >= 0) {
                cursor.getString(nameIndex)?.trim()?.takeIf { it.isNotEmpty() }?.let { name = it }
              }
            }
          }
          val bytes = contentResolver.openInputStream(uri)?.use { input ->
            val out = ByteArrayOutputStream()
            val buffer = ByteArray(64 * 1024)
            var totalRead = 0L
            while (true) {
              val read = input.read(buffer)
              if (read < 0) break
              totalRead += read
              if (totalRead > MAX_FILE_BYTES) return@use null
              out.write(buffer, 0, read)
            }
            out.toByteArray()
          }
          if (bytes == null) {
            errors.put("Файл «$name» больше 25 МБ — не прикреплён.")
            continue
          }
          if (total + bytes.size > MAX_TOTAL_BYTES) {
            errors.put("Файл «$name» не прикреплён: суммарный размер вложений больше 50 МБ.")
            continue
          }
          total += bytes.size
          val mime = contentResolver.getType(uri)?.takeIf { it.isNotBlank() }
            ?: "application/octet-stream"
          items.put(
            JSONObject()
              .put("name", name)
              .put("mime", mime)
              .put("size", bytes.size.toLong())
              .put("dataBase64", Base64.encodeToString(bytes, Base64.NO_WRAP)),
          )
        } catch (_: Exception) {
          errors.put("Не удалось прочитать выбранный файл.")
        }
      }
      val payload = JSONObject().put("items", items).put("errors", errors).toString()
      val quoted = JSONObject.quote(payload)
      runOnUiThread {
        webView?.evaluateJavascript(
          "window.__wbsFilesPicked && window.__wbsFilesPicked($quoted)",
          null,
        )
      }
    }.start()
  }

  // ----- Notifications -----

  private fun createNotificationChannel() {
    if (Build.VERSION.SDK_INT < Build.VERSION_CODES.O) return
    val manager = getSystemService(NotificationManager::class.java) ?: return
    if (manager.getNotificationChannel(CHANNEL_ID) != null) return
    val channel = NotificationChannel(
      CHANNEL_ID,
      getString(R.string.notification_channel_name),
      NotificationManager.IMPORTANCE_HIGH,
    ).apply {
      description = getString(R.string.notification_channel_description)
      enableLights(true)
      lightColor = Color.parseColor("#A78BFA")
      enableVibration(true)
      lockscreenVisibility = Notification.VISIBILITY_PRIVATE
      setShowBadge(true)
    }
    manager.createNotificationChannel(channel)
  }

  private fun notificationsAllowed(): Boolean {
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
      val granted = ContextCompat.checkSelfPermission(
        this,
        Manifest.permission.POST_NOTIFICATIONS,
      ) == PackageManager.PERMISSION_GRANTED
      if (!granted) return false
    }
    return NotificationManagerCompat.from(this).areNotificationsEnabled()
  }

  private fun emitNotificationPermission(granted: Boolean) {
    webView?.post {
      webView?.evaluateJavascript(
        "window.__wbsNotificationPermission && window.__wbsNotificationPermission($granted)",
        null,
      )
    }
  }

  /** Builds and posts one branded WBS Mail notification from the JSON payload sent by the UI. */
  private fun showMailNotification(data: JSONObject) {
    if (!notificationsAllowed()) {
      emitNotificationPermission(false)
      return
    }
    val messageId = data.optLong("message_id", 0L)
    val mailboxId = data.optString("mailbox_id", "")
    val senderEmail = data.optString("sender_email", "").trim()
    val sender = data.optString("sender", "").trim().ifEmpty {
      senderEmail.ifEmpty { "Новый отправитель" }
    }
    val subject = data.optString("subject", "").trim().ifEmpty { "Без темы" }
    val snippet = data.optString("snippet", "").trim()
    val mailbox = data.optString("mailbox", "").trim().ifEmpty { "Почта" }
    val address = data.optString("address", "").trim()
    val hasAttachments = data.optBoolean("has_attachments", false)
    val mailboxLine = if (address.isNotEmpty()) "$mailbox · $address" else mailbox
    val preview = snippet.ifEmpty {
      if (hasAttachments) "Письмо с вложением" else "Откройте письмо в WBS Mail"
    }
    val showSenderEmail = senderEmail.isNotEmpty() && !senderEmail.equals(sender, ignoreCase = true)

    // Collapsed row and heads-up use the standard Android template (large postmark icon,
    // sender, subject + preview) so they stay native and never clip inside the system
    // heads-up card; the sender name gets the full title line. Expanding reveals the
    // branded WBS Mail card with the mailbox, sender, subject, preview and action.
    val expanded = RemoteViews(packageName, R.layout.notification_mail_expanded).apply {
      setTextViewText(R.id.notif_header_title, "Новое письмо")
      setTextViewText(R.id.notif_mailbox, mailboxLine)
      setTextViewText(R.id.notif_chip, "НОВОЕ")
      setTextViewText(R.id.notif_sender, sender)
      setTextViewText(R.id.notif_sender_email, senderEmail)
      setViewVisibility(
        R.id.notif_sender_email,
        if (showSenderEmail) View.VISIBLE else View.GONE,
      )
      setTextViewText(R.id.notif_subject, subject)
      setTextViewText(
        R.id.notif_snippet,
        snippet.ifEmpty { "Откройте письмо, чтобы прочитать его целиком." },
      )
      setTextViewText(R.id.notif_attachment, if (hasAttachments) "С вложением" else "")
    }

    fun tapIntent(action: String): PendingIntent {
      val intent = Intent(this, MainActivity::class.java).apply {
        this.action = action
        flags = Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_CLEAR_TOP
        putExtra(EXTRA_MESSAGE_ID, messageId)
        putExtra(EXTRA_MAILBOX_ID, mailboxId)
      }
      return PendingIntent.getActivity(
        this,
        messageId.toInt(),
        intent,
        PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
      )
    }

    val contentIntent = tapIntent(ACTION_OPEN_MAIL)
    val buttonIntent = tapIntent(ACTION_OPEN_MAIL_BUTTON)
    expanded.setOnClickPendingIntent(R.id.notif_expanded_root, contentIntent)
    expanded.setOnClickPendingIntent(R.id.notif_expanded_button, buttonIntent)

    val brand = BitmapFactory.decodeResource(resources, R.drawable.ic_notif_brand)
    val notification = NotificationCompat.Builder(this, CHANNEL_ID)
      .setSmallIcon(R.drawable.ic_stat_wbs)
      .setLargeIcon(brand)
      .setColor(Color.parseColor("#8B5CF6"))
      .setColorized(false)
      .setContentTitle(sender)
      .setContentText("$subject — $preview")
      .setWhen(System.currentTimeMillis())
      .setShowWhen(true)
      .setPriority(NotificationCompat.PRIORITY_HIGH)
      .setDefaults(NotificationCompat.DEFAULT_ALL)
      .setCategory(NotificationCompat.CATEGORY_EMAIL)
      .setVisibility(NotificationCompat.VISIBILITY_PRIVATE)
      .setAutoCancel(true)
      .setOnlyAlertOnce(false)
      .setContentIntent(contentIntent)
      .setCustomBigContentView(expanded)
      .build()

    try {
      NotificationManagerCompat.from(this).notify(messageId.toInt(), notification)
    } catch (_: SecurityException) {
      emitNotificationPermission(false)
    }
  }

  private inner class ThemeBridge {
    /** Keeps transient system-bar icons readable in both in-app themes. */
    @JavascriptInterface
    fun setDark(dark: Boolean) {
      runOnUiThread {
        WindowCompat.getInsetsController(window, window.decorView).apply {
          isAppearanceLightStatusBars = !dark
          isAppearanceLightNavigationBars = !dark
        }
      }
    }

    /** "granted" | "prompt" (system dialog not shown yet) | "denied" (only Settings can help). */
    @JavascriptInterface
    fun notificationPermission(): String {
      if (notificationsAllowed()) return "granted"
      if (Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU) return "denied"
      val asked = getSharedPreferences(PREFS, Context.MODE_PRIVATE)
        .getBoolean(KEY_NOTIF_ASKED, false)
      return if (asked) "denied" else "prompt"
    }

    /** Shows the Android 13+ runtime permission dialog; the result arrives via JS callback. */
    @JavascriptInterface
    fun requestNotificationPermission() {
      runOnUiThread {
        if (notificationsAllowed()) {
          emitNotificationPermission(true)
          return@runOnUiThread
        }
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU) {
          emitNotificationPermission(false)
          return@runOnUiThread
        }
        getSharedPreferences(PREFS, Context.MODE_PRIVATE)
          .edit()
          .putBoolean(KEY_NOTIF_ASKED, true)
          .apply()
        try {
          notificationPermissionLauncher.launch(Manifest.permission.POST_NOTIFICATIONS)
        } catch (_: Exception) {
          emitNotificationPermission(false)
        }
      }
    }

    /** Opens the system notification settings of WBS Mail (used after a permanent denial). */
    @JavascriptInterface
    fun openNotificationSettings() {
      runOnUiThread {
        val primary = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
          Intent(Settings.ACTION_APP_NOTIFICATION_SETTINGS)
            .putExtra(Settings.EXTRA_APP_PACKAGE, packageName)
        } else {
          Intent(
            Settings.ACTION_APPLICATION_DETAILS_SETTINGS,
            Uri.parse("package:$packageName"),
          )
        }
        try {
          primary.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
          startActivity(primary)
        } catch (_: Exception) {
          try {
            startActivity(
              Intent(
                Settings.ACTION_APPLICATION_DETAILS_SETTINGS,
                Uri.parse("package:$packageName"),
              ).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK),
            )
          } catch (_: Exception) {
            // No settings activity on this device: nothing else to do.
          }
        }
      }
    }

    /** Posts a branded "new mail" notification. Payload is a JSON string built by the UI. */
    @JavascriptInterface
    fun postMailNotification(payloadJson: String) {
      runOnUiThread {
        try {
          showMailNotification(JSONObject(payloadJson))
        } catch (_: Exception) {
          // Malformed payload from the UI: drop it instead of crashing the app.
        }
      }
    }

    /** Opens an allow-listed page (GitHub / WBS / official app-password pages) in the system browser. */
    @JavascriptInterface
    fun openUrl(url: String) {
      val trimmed = url.trim()
      val exactPages = listOf(
        "https://myaccount.google.com/apppasswords",
        "https://id.yandex.ru/security/app-passwords",
        "https://account.mail.ru/user/2-step-auth/passwords/",
        "https://account.apple.com/",
        "https://login.yahoo.com/account/security",
      )
      val projectPages = listOf(
        "https://github.com/woparh/wbs-mail",
        "https://wopblockstudio.ru",
      )
      val allowed = exactPages.any {
        trimmed == it || trimmed.startsWith("$it?") || trimmed.startsWith("$it#")
      } || projectPages.any {
        trimmed == it ||
          trimmed.startsWith("$it/") ||
          trimmed.startsWith("$it?") ||
          trimmed.startsWith("$it#")
      }
      if (!allowed) return
      runOnUiThread {
        try {
          startActivity(
            Intent(Intent.ACTION_VIEW, Uri.parse(trimmed)).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK),
          )
        } catch (_: Exception) {
          // No browser activity on the device: nothing else to do.
        }
      }
    }

    /** Returns and clears the pending notification tap (cold start deep link), or null. */
    @JavascriptInterface
    fun consumePendingNotificationTap(): String? = synchronized(this@MainActivity) {
      val value = pendingNotificationTap
      pendingNotificationTap = null
      value
    }

    /** Opens the system document picker; files return via window.__wbsFilesPicked. */
    @JavascriptInterface
    fun pickFiles() {
      runOnUiThread {
        try {
          filePickerLauncher.launch(arrayOf("*/*"))
        } catch (_: Exception) {
          val payload = JSONObject()
            .put("items", JSONArray())
            .put("errors", JSONArray().put("Не удалось открыть выбор файлов"))
            .toString()
          val quoted = JSONObject.quote(payload)
          webView?.evaluateJavascript(
            "window.__wbsFilesPicked && window.__wbsFilesPicked($quoted)",
            null,
          )
        }
      }
    }
  }

  companion object {
    private const val CHANNEL_ID = "wbs_mail_incoming"
    private const val ACTION_OPEN_MAIL = "ru.wopblockstudio.mail.action.OPEN_MAIL"
    private const val ACTION_OPEN_MAIL_BUTTON = "ru.wopblockstudio.mail.action.OPEN_MAIL_BUTTON"
    private const val EXTRA_MESSAGE_ID = "wbs_mail_message_id"
    private const val EXTRA_MAILBOX_ID = "wbs_mail_mailbox_id"
    private const val PREFS = "wbs_mail_prefs"
    private const val KEY_NOTIF_ASKED = "notif_permission_asked"
    private const val MAX_FILES = 20
    private const val MAX_FILE_BYTES = 25L * 1024 * 1024
    private const val MAX_TOTAL_BYTES = 50L * 1024 * 1024
  }
}
