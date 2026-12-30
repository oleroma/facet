package dev.facet.viewer

import java.io.File

/** Same list as FORMATS in crates/library/src/lib.rs, packaging/facet.nsi and the manifest. */
val EXTENSIONS = setOf("stl", "obj", "glb", "gltf", "ply", "3mf", "fbx", "dae", "off", "3ds", "amf", "wrl")

fun isModel(name: String) = name.substringAfterLast('.', "").lowercase() in EXTENSIONS

fun isZip(name: String) = name.endsWith(".zip", ignoreCase = true)

/** Types that say which model format it is when a file comes without a name. */
private val TYPE_EXTENSIONS = mapOf(
    "model/stl" to "stl", "application/sla" to "stl", "application/vnd.ms-pki.stl" to "stl",
    "model/obj" to "obj", "application/x-tgif" to "obj",
    "model/gltf-binary" to "glb", "model/gltf+json" to "gltf",
    "model/3mf" to "3mf", "application/vnd.ms-package.3dmanufacturing-3dmodel+xml" to "3mf",
    "model/vnd.collada+xml" to "dae", "model/vrml" to "wrl",
    "application/zip" to "zip", "application/x-zip-compressed" to "zip",
    "application/x-3ds" to "3ds", "image/x-3ds" to "3ds",
)

/** The name to keep a shared file under: its own, with the ending its type stands for if it has none. */
fun modelName(name: String?, type: String?): String {
    val plain = (name ?: "model").replace(Regex("""[/\\\u0000]"""), "_")
    val ending = TYPE_EXTENSIONS[type]
    return if (isModel(plain) || isZip(plain) || ending == null) plain else "$plain.$ending"
}

/** The type to announce a model with, so that Android offers the apps that open it. */
fun modelType(name: String) = when (name.substringAfterLast('.').lowercase()) {
    "stl" -> "model/stl"
    "obj" -> "model/obj"
    "glb" -> "model/gltf-binary"
    "gltf" -> "model/gltf+json"
    "3mf" -> "model/3mf"
    "dae" -> "model/vnd.collada+xml"
    "wrl" -> "model/vrml"
    else -> "application/octet-stream"
}

/** Shared storage as apps see it. Files opened through another app can show the path below it. */
private val STORAGE_ALIASES = listOf(
    Regex("^/mnt/(?:user|pass_through|installer|androidwritable)/\\d+/(.*)$") to "/storage/$1",
    Regex("^/data/media/(\\d+)/(.*)$") to "/storage/emulated/$1/$2",
    Regex("^/mnt/media_rw/(.*)$") to "/storage/$1",
)

fun appPath(path: String): String =
    STORAGE_ALIASES.firstOrNull { (from, _) -> from.matches(path) }?.let { (from, to) -> from.replace(path, to) } ?: path

/** Is [file] somewhere below [folder]? Both may contain "..". */
fun isInside(folder: File, file: File): Boolean =
    file.canonicalFile != folder.canonicalFile && file.canonicalFile.startsWith(folder.canonicalFile)
