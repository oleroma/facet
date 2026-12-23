package dev.facet.viewer

import java.util.concurrent.TimeUnit
import org.eclipse.jgit.lib.Config
import org.eclipse.jgit.lib.ConfigConstants
import org.eclipse.jgit.storage.file.FileBasedConfig
import org.eclipse.jgit.util.FS
import org.eclipse.jgit.util.SystemReader

/**
 * Android has no git settings outside repositories. JGit would look for a git program to find them, and
 * would write test files into a repository to measure how exact its file times are; this answers both.
 */
class QuietSystemReader(private val system: SystemReader) : SystemReader.Delegate(system) {
    override fun openSystemConfig(parent: Config?, fs: FS): FileBasedConfig = NoFile(parent, fs)
    override fun openUserConfig(parent: Config?, fs: FS): FileBasedConfig = NoFile(parent, fs)
    override fun openJGitConfig(parent: Config?, fs: FS): FileBasedConfig = NoFile(parent, fs)
    override fun getHostname() = "localhost"

    private class NoFile(parent: Config?, fs: FS) : FileBasedConfig(parent, null, fs) {
        override fun load() = Unit
        override fun save() = Unit
        override fun isOutdated() = false

        override fun getTimeUnit(section: String, subsection: String?, name: String, default: Long, unit: TimeUnit): Long =
            if (section == ConfigConstants.CONFIG_FILESYSTEM_SECTION) unit.convert(FILE_TIME_MS, TimeUnit.MILLISECONDS)
            else super.getTimeUnit(section, subsection, name, default, unit)
    }

    companion object {
        private const val FILE_TIME_MS = 1000L

        fun install() {
            val now = SystemReader.getInstance()
            if (now !is QuietSystemReader) SystemReader.setInstance(QuietSystemReader(now))
        }
    }
}
