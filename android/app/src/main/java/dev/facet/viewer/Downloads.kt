package dev.facet.viewer

import java.io.File
import java.io.IOException
import java.io.InputStream
import java.io.RandomAccessFile
import java.util.concurrent.ConcurrentHashMap

/**
 * Files of releases and builds, downloaded from GitHub once and kept in [folder] until newer ones need
 * the [room]. [fetch] opens the file at a path of GitHub's API; [tell] hears how much of it is here.
 */
class Downloads(
    private val folder: File,
    private val room: Long = ROOM,
    private val fetch: (path: String) -> InputStream,
    private val tell: (path: String, got: Long) -> Unit,
) {
    private class Load {
        @Volatile var isStopped = false
    }

    private val running = ConcurrentHashMap<String, Load>()

    /** Downloads [path] unless it is here already. A second call for the same path waits for the first. */
    fun get(path: String) {
        val file = place(path)
        val load = running.computeIfAbsent(path) { Load() }
        synchronized(load) {
            try {
                if (file.setLastModified(System.currentTimeMillis())) return
                download(path, file, load)
            } finally {
                running.remove(path, load)
            }
        }
        tidy(file)
    }

    fun stop(path: String) {
        running[path]?.isStopped = true
    }

    /** The file that [source] names: a download, or a zip on the phone. */
    fun file(source: String): File {
        if (source.startsWith(SOURCE)) return place(source.removePrefix(SOURCE))
        if (!isZip(source)) throw IOException("Not a zip")
        return File(source)
    }

    private fun place(path: String): File {
        RELEASE.matchEntire(path)?.let { return File(folder, "release-${it.groupValues[1]}") }
        BUILD.matchEntire(path)?.let { return File(folder, "build-${it.groupValues[1]}") }
        throw IOException("Bad address")
    }

    private fun download(path: String, file: File, load: Load) {
        folder.mkdirs()
        // Written aside first, so that half a file is never taken for a whole one.
        val aside = File.createTempFile("part", PART, folder)
        try {
            fetch(path).use { from -> aside.outputStream().use { to -> copy(from, to::write, load) { tell(path, it) } } }
            if (!aside.renameTo(file)) throw IOException("The download could not be kept")
        } finally {
            aside.delete()
        }
    }

    private fun copy(from: InputStream, write: (ByteArray, Int, Int) -> Unit, load: Load, told: (Long) -> Unit) {
        val buffer = ByteArray(1 shl 16)
        var got = 0L
        var last = 0L
        while (true) {
            if (load.isStopped) throw IOException("Stopped")
            val n = from.read(buffer)
            if (n < 0) return
            write(buffer, 0, n)
            got += n
            val now = System.currentTimeMillis()
            if (now - last < TELL_EVERY_MS) continue
            last = now
            told(got)
        }
    }

    /** Removes the downloads that were used longest ago, until the rest fits. */
    private fun tidy(last: File) {
        val kept = folder.listFiles().orEmpty().filter { !it.name.endsWith(PART) }.sortedBy { it.lastModified() }
        var total = kept.sumOf { it.length() }
        for (old in kept) {
            if (total <= room) return
            if (old == last) continue
            total -= old.length()
            old.delete()
        }
    }

    companion object {
        private const val ROOM = 1L shl 30
        private const val TELL_EVERY_MS = 100L
        private const val SOURCE = "github:"
        private const val PART = ".part"
        private val RELEASE = Regex("^/repos/[\\w.-]+/[\\w.-]+/releases/assets/(\\d+)$")
        private val BUILD = Regex("^/repos/[\\w.-]+/[\\w.-]+/actions/artifacts/(\\d+)/zip$")
    }
}

/** [length] bytes from [start], which counts from the end when it is negative, or fewer where the file ends. */
fun readPart(file: File, start: Long, length: Int): ByteArray {
    if (!file.isFile) throw IOException("${file.name} is not there any more")
    return RandomAccessFile(file, "r").use {
        val size = it.length()
        val from = (if (start < 0) maxOf(0, size + start) else start).coerceAtMost(size)
        it.seek(from)
        ByteArray(minOf(length.toLong(), size - from).toInt()).also(it::readFully)
    }
}
