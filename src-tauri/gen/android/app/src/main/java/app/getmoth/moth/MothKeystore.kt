package app.getmoth.moth

import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.Base64
import java.security.KeyStore
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

class KeyGoneException : Exception("key gone")

// The AES-GCM key in the Android Keystore that seals Moth's secrets (store sign-ins, the sync key).
// One place for the app's plugin commands and for the background job's Rust pass, which calls
// sealForRust / openForRust over JNI (android_background.rs) because no Tauri plugin is there to ask.
object MothKeystore {
    private const val ALIAS = "moth_secrets"
    private const val TRANSFORM = "AES/GCM/NoPadding"
    private const val IV_BYTES = 12
    private const val TAG_BITS = 128

    @Synchronized
    private fun key(): SecretKey {
        val store = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
        (store.getKey(ALIAS, null) as? SecretKey)?.let { return it }
        val spec = KeyGenParameterSpec.Builder(ALIAS, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
            .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
            .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
            .setKeySize(256)
            .build()
        return KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore").apply { init(spec) }.generateKey()
    }

    fun seal(plain: ByteArray): ByteArray {
        val cipher = Cipher.getInstance(TRANSFORM)
        cipher.init(Cipher.ENCRYPT_MODE, key())
        return cipher.iv + cipher.doFinal(plain)
    }

    // Throws KeyGoneException when the key that sealed it no longer exists (reinstall, new lock screen).
    fun open(sealed: ByteArray): ByteArray {
        if (sealed.size <= IV_BYTES) throw KeyGoneException()
        try {
            val cipher = Cipher.getInstance(TRANSFORM)
            cipher.init(Cipher.DECRYPT_MODE, key(), GCMParameterSpec(TAG_BITS, sealed, 0, IV_BYTES))
            return cipher.doFinal(sealed, IV_BYTES, sealed.size - IV_BYTES)
        } catch (e: javax.crypto.AEADBadTagException) {
            throw KeyGoneException()
        } catch (e: android.security.keystore.KeyPermanentlyInvalidatedException) {
            throw KeyGoneException()
        }
    }

    // "hardware", "software", "none" or "unknown", for Check this device.
    fun kind(): String {
        return try {
            val store = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
            val k = store.getKey(ALIAS, null) as? SecretKey ?: return "none"
            val info = javax.crypto.SecretKeyFactory.getInstance(k.algorithm, "AndroidKeyStore").getKeySpec(k, android.security.keystore.KeyInfo::class.java) as android.security.keystore.KeyInfo
            if (info.isInsideSecureHardware) "hardware" else "software"
        } catch (e: Exception) {
            "unknown"
        }
    }

    // Called from Rust over JNI. Base64 in, base64 out; a failure is text starting with "!", never an exception.
    fun sealForRust(plain: String): String {
        return try {
            Base64.encodeToString(seal(Base64.decode(plain, Base64.NO_WRAP)), Base64.NO_WRAP)
        } catch (e: Exception) {
            "!cannot seal"
        }
    }

    fun openForRust(sealed: String): String {
        return try {
            Base64.encodeToString(open(Base64.decode(sealed, Base64.NO_WRAP)), Base64.NO_WRAP)
        } catch (e: KeyGoneException) {
            "!key gone"
        } catch (e: Exception) {
            "!cannot open"
        }
    }
}
