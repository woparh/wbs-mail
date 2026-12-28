package ru.wopblockstudio.mail

import android.content.Context
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.Base64
import java.security.KeyStore
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

/**
 * Android Keystore-backed storage for mailbox passwords and OAuth token bundles.
 *
 * The Rust engine calls these methods through JNI (`AndroidSecretStore`). Only the encrypted
 * payload (random IV + AES-256-GCM ciphertext, Base64) is written to private SharedPreferences;
 * the non-exportable AES key lives in AndroidKeyStore and never leaves it. SQLite, logs and
 * preferences never receive the plaintext secret.
 */
object SecretStoreBridge {
  private const val PREFS_NAME = "wbs_mail_secrets"
  private const val KEY_ALIAS = "wbs_mail_account_secrets_v1"
  private const val KEYSTORE = "AndroidKeyStore"
  private const val TRANSFORMATION = "AES/GCM/NoPadding"
  private const val GCM_TAG_BITS = 128
  private const val IV_SEPARATOR = ":"

  @JvmStatic
  @Synchronized
  fun setSecret(context: Context, key: String, value: String): Boolean {
    return try {
      val cipher = Cipher.getInstance(TRANSFORMATION)
      cipher.init(Cipher.ENCRYPT_MODE, getOrCreateKey())
      val ciphertext = cipher.doFinal(value.toByteArray(Charsets.UTF_8))
      val payload =
        Base64.encodeToString(cipher.iv, Base64.NO_WRAP) +
          IV_SEPARATOR +
          Base64.encodeToString(ciphertext, Base64.NO_WRAP)
      prefs(context).edit().putString(key, payload).commit()
    } catch (_: Exception) {
      false
    }
  }

  /**
   * Returns the decrypted secret, null when no entry exists for [key], or throws when the
   * Android Keystore key is missing/invalidated and the entry cannot be decrypted.
   */
  @JvmStatic
  @Synchronized
  fun getSecret(context: Context, key: String): String? {
    val payload = prefs(context).getString(key, null) ?: return null
    val parts = payload.split(IV_SEPARATOR, limit = 2)
    if (parts.size != 2) {
      throw IllegalStateException("Повреждённые данные хранилища паролей.")
    }
    val iv =
      try {
        Base64.decode(parts[0], Base64.NO_WRAP)
      } catch (error: Exception) {
        throw IllegalStateException("Повреждённые данные хранилища паролей.", error)
      }
    val ciphertext =
      try {
        Base64.decode(parts[1], Base64.NO_WRAP)
      } catch (error: Exception) {
        throw IllegalStateException("Повреждённые данные хранилища паролей.", error)
      }
    val secretKey =
      getExistingKey()
        ?: throw IllegalStateException(
          "Ключ Android Keystore не найден. Удалите ящик и добавьте его заново.",
        )
    return try {
      val cipher = Cipher.getInstance(TRANSFORMATION)
      cipher.init(Cipher.DECRYPT_MODE, secretKey, GCMParameterSpec(GCM_TAG_BITS, iv))
      String(cipher.doFinal(ciphertext), Charsets.UTF_8)
    } catch (error: Exception) {
      throw IllegalStateException("Не удалось расшифровать пароль в Android Keystore.", error)
    }
  }

  @JvmStatic
  @Synchronized
  fun deleteSecret(context: Context, key: String) {
    prefs(context).edit().remove(key).commit()
  }

  private fun prefs(context: Context) =
    context.applicationContext.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)

  private fun keyStore(): KeyStore = KeyStore.getInstance(KEYSTORE).apply { load(null) }

  private fun getExistingKey(): SecretKey? = keyStore().getKey(KEY_ALIAS, null) as? SecretKey

  private fun getOrCreateKey(): SecretKey {
    getExistingKey()?.let { return it }
    val generator = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, KEYSTORE)
    generator.init(
      KeyGenParameterSpec.Builder(
        KEY_ALIAS,
        KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT,
      )
        .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
        .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
        .setKeySize(256)
        .setRandomizedEncryptionRequired(true)
        .build(),
    )
    return generator.generateKey()
  }
}
