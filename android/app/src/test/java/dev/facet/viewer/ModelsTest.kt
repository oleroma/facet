package dev.facet.viewer

import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class ModelsTest {
    @Test
    fun `names a shared model after its type when its name has no ending`() {
        assertEquals("cup.STL", modelName("cup.STL", "application/octet-stream"))
        assertEquals("cup.glb", modelName("cup", "model/gltf-binary"))
        assertEquals("a_b.stl", modelName("a/b.stl", null))
        assertEquals("parts.zip", modelName("parts", "application/zip"))
        assertEquals("notes.txt", modelName("notes.txt", "text/plain"))
    }

    @Test
    fun `finds the path that apps use for a file opened through another app`() {
        assertEquals("/storage/emulated/0/a/b.stl", appPath("/mnt/user/0/emulated/0/a/b.stl"))
        assertEquals("/storage/emulated/0/a/b.stl", appPath("/data/media/0/a/b.stl"))
        assertEquals("/storage/1A2B-3C4D/b.stl", appPath("/mnt/media_rw/1A2B-3C4D/b.stl"))
        assertEquals("/storage/emulated/0/b.stl", appPath("/storage/emulated/0/b.stl"))
    }

    @Test
    fun `keeps companions inside the model's folder`() {
        assertTrue(isInside(File("/a/b"), File("/a/b/c/../d.mtl")))
        assertFalse(isInside(File("/a/b"), File("/a/b/../d.mtl")))
        assertFalse(isInside(File("/a/b"), File("/a/bc/d.mtl")))
    }
}
