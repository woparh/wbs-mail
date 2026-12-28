package ru.wopblockstudio.mail

import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Build
import android.provider.Settings
import androidx.core.content.FileProvider
import java.io.File

/**
 * Installs a downloaded WBS Mail update APK through the Android package installer.
 *
 * Android never installs APKs silently: the user confirms in the system installer, and the
 * first time grants "install unknown apps" for WBS Mail. When that permission screen is
 * opened, the pending APK path is remembered and the installer is resumed from onResume once
 * the user returns with the permission granted.
 */
object ApkUpdateBridge {
  private const val PREFS = "wbs_mail_prefs"

  /**
   * Absolute path of the installed APK (`/data/app/.../base.apk`). Delta updates read it to
   * rebuild the next APK from a small patch instead of downloading the whole file again.
   */
  @JvmStatic
  fun currentApkPath(context: Context): String = context.applicationInfo.sourceDir
  private const val KEY_PENDING_APK = "pending_update_apk"
  private const val KEY_PENDING_AT = "pending_update_at"
  private const val PENDING_TTL_MS = 15 * 60 * 1000L

  @JvmStatic
  fun install(context: Context, path: String): String {
    val file = File(path)
    if (!file.isFile) return "Файл обновления не найден. Скачайте обновление ещё раз."
    if (needsInstallPermission(context)) {
      val prefs = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
      prefs
        .edit()
        .putString(KEY_PENDING_APK, path)
        .putLong(KEY_PENDING_AT, System.currentTimeMillis())
        .apply()
      return if (openInstallPermissionSettings(context)) {
        "settings"
      } else {
        clearPending(context)
        "Не удалось открыть настройки разрешения установки."
      }
    }
    clearPending(context)
    return if (launchInstaller(context, file)) {
      "installer"
    } else {
      "Системный установщик Android недоступен."
    }
  }

  /** Continues a pending install after the user returns from the permission screen. */
  @JvmStatic
  fun resumePending(context: Context) {
    val prefs = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
    val path = prefs.getString(KEY_PENDING_APK, null) ?: return
    val savedAt = prefs.getLong(KEY_PENDING_AT, 0L)
    if (savedAt > 0 && System.currentTimeMillis() - savedAt > PENDING_TTL_MS) {
      clearPending(context)
      return
    }
    if (needsInstallPermission(context)) return
    clearPending(context)
    val file = File(path)
    if (!file.isFile) return
    launchInstaller(context, file)
  }

  private fun needsInstallPermission(context: Context): Boolean =
    Build.VERSION.SDK_INT >= Build.VERSION_CODES.O &&
      !context.packageManager.canRequestPackageInstalls()

  private fun clearPending(context: Context) {
    context
      .getSharedPreferences(PREFS, Context.MODE_PRIVATE)
      .edit()
      .remove(KEY_PENDING_APK)
      .remove(KEY_PENDING_AT)
      .apply()
  }

  private fun openInstallPermissionSettings(context: Context): Boolean {
    return try {
      val intent = Intent(
        Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES,
        Uri.parse("package:${context.packageName}"),
      ).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
      context.startActivity(intent)
      true
    } catch (_: Exception) {
      false
    }
  }

  private fun launchInstaller(context: Context, file: File): Boolean {
    return try {
      val uri = FileProvider.getUriForFile(
        context,
        "${context.packageName}.fileprovider",
        file,
      )
      val intent = Intent(Intent.ACTION_VIEW).apply {
        setDataAndType(uri, "application/vnd.android.package-archive")
        addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_GRANT_READ_URI_PERMISSION)
      }
      context.startActivity(intent)
      true
    } catch (_: Exception) {
      false
    }
  }
}
