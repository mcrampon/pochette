package io.github.mcrampon.pochette

import android.Manifest
import android.content.Context
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.os.Environment
import android.os.storage.StorageManager
import android.provider.DocumentsContract
import androidx.core.content.ContextCompat

/** What the folders picked in the system's picker are on: the phone's storage, or a card. */
private const val EXTERNAL_STORAGE = "com.android.externalstorage.documents"

/**
 * What reading the user's music takes: their audio, and their images for the covers beside it, from Android
 * 13 on; their storage before, and writing in it, for the albums from their other devices, up to Android 10.
 */
val musicPermissions: Array<String> =
    when {
        Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU ->
            arrayOf(Manifest.permission.READ_MEDIA_AUDIO, Manifest.permission.READ_MEDIA_IMAGES)
        Build.VERSION.SDK_INT > Build.VERSION_CODES.Q -> arrayOf(Manifest.permission.READ_EXTERNAL_STORAGE)
        else -> arrayOf(Manifest.permission.READ_EXTERNAL_STORAGE, Manifest.permission.WRITE_EXTERNAL_STORAGE)
    }

/** Whether the app may read the user's music: without the covers beside it, it still plays. */
fun canReadMusic(context: Context): Boolean =
    ContextCompat.checkSelfPermission(context, musicPermissions.first()) == PackageManager.PERMISSION_GRANTED

/**
 * The folder `tree` picked in the system's picker, as a path on the phone, which the core reads: none for a
 * folder elsewhere, as in a cloud, which has no path.
 */
fun folderPath(context: Context, tree: Uri): String? {
    if (tree.authority != EXTERNAL_STORAGE) return null
    // "primary:Music/Albums", or "1A2B-3C4D:Music" on a card.
    val id = DocumentsContract.getTreeDocumentId(tree)
    val volume = id.substringBefore(':')
    val inside = id.substringAfter(':', "").trim('/')
    val root =
        if (volume == "primary") {
            Environment.getExternalStorageDirectory().path
        } else {
            val card =
                if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
                    context
                        .getSystemService(StorageManager::class.java)
                        .storageVolumes
                        .find { it.uuid.equals(volume, ignoreCase = true) }
                        ?.directory
                        ?.path
                } else {
                    null
                }
            card ?: "/storage/$volume"
        }
    return if (inside.isEmpty()) root else "$root/$inside"
}

/** A folder as people read it: `Music/Albums` on the phone's storage, its path elsewhere. */
fun folderLabel(path: String): String {
    val storage = Environment.getExternalStorageDirectory().path
    return when {
        path == storage -> "/"
        path.startsWith("$storage/") -> path.removePrefix("$storage/")
        else -> path
    }
}
