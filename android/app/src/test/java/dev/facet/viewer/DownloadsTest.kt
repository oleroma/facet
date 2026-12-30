package dev.facet.viewer

import java.io.File
import java.io.IOException
import java.io.InputStream
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertThrows
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

class DownloadsTest {
    @get:Rule val temp = TemporaryFolder()
    private val asked = mutableListOf<String>()
    private fun asset(id: Int) = "/repos/ann/cups/releases/assets/$id"
    private fun names() = temp.root.list().orEmpty().toSet()

    private fun downloads(room: Long = 100, answer: (String) -> InputStream = { "12345678".byteInputStream() }) =
        Downloads(temp.root, room, fetch = { asked += it; answer(it) }, tell = { _, _ -> })

    @Test
    fun `downloads a file once and reads parts of it`() {
        val downloads = downloads()
        repeat(2) { downloads.get(asset(1)) }
        assertEquals(1, asked.size)
        val file = downloads.file("github:${asset(1)}")
        assertArrayEquals("78".toByteArray(), readPart(file, -2, 9))
        assertArrayEquals("345".toByteArray(), readPart(file, 2, 3))
        assertArrayEquals("12345678".toByteArray(), readPart(file, -50, 50))
        assertEquals(0, readPart(file, 20, 5).size)
    }

    @Test
    fun `takes only release files, builds and zips`() {
        val downloads = downloads()
        for (path in listOf("/user", "/repos/ann/cups/releases/assets/1/../2", "https://example.com/1")) assertThrows(IOException::class.java) { downloads.get(path) }
        assertThrows(IOException::class.java) { downloads.file("/data/data/dev.facet.viewer/files/github") }
        assertEquals(File("/storage/a.ZIP"), downloads.file("/storage/a.ZIP"))
        assertEquals(emptyList<String>(), asked)
    }

    @Test
    fun `leaves nothing behind when a download stops`() {
        lateinit var downloads: Downloads
        downloads = downloads { path -> object : InputStream() {
            override fun read(): Int { downloads.stop(path); return 1 }
        } }
        assertEquals("Stopped", assertThrows(IOException::class.java) { downloads.get(asset(1)) }.message)
        assertEquals(emptySet<String>(), names())
    }

    @Test
    fun `drops the download that was used longest ago when there is no room`() {
        val downloads = downloads(room = 16)
        for (id in 1..2) { downloads.get(asset(id)); File(temp.root, "release-$id").setLastModified(id * 1000L) }
        downloads.get(asset(3))
        assertEquals(setOf("release-2", "release-3"), names())
    }
}
