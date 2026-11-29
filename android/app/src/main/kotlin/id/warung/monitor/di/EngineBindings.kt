package id.warung.monitor.di

import android.content.Context
import dagger.Module
import dagger.Provides
import dagger.hilt.InstallIn
import dagger.hilt.android.qualifiers.ApplicationContext
import dagger.hilt.components.SingletonComponent
import id.warung.monitor.engine.EngineLoadLog
import id.warung.monitor.engine.EngineLogDirectory
import java.io.File
import javax.inject.Inject
import javax.inject.Singleton

/**
 * Install stamp of the running APK, or `null` when the platform refuses.
 *
 * Both halves matter: `lastUpdateTime` changes on every install, and the
 * version code makes the stamp readable when diagnosing a device. The format
 * matches `EngineAssetPaths`, so a model refresh and a native retry agree on
 * what "same install" means.
 */
@Singleton
class PackageInstallStamp @Inject constructor(
    @param:ApplicationContext private val context: Context,
) : InstallStamp {

    override fun current(): String? = runCatching {
        val info = context.packageManager.getPackageInfo(context.packageName, 0)
        "${info.longVersionCode}:${info.lastUpdateTime}"
    }.getOrNull()
}

@Module
@InstallIn(SingletonComponent::class)
object EngineBindings {

    @Provides
    @Singleton
    fun provideInstallStamp(stamp: PackageInstallStamp): InstallStamp = stamp

    @Provides
    @Singleton
    fun provideEngineLoadDiagnostics(
        @ApplicationContext context: Context,
    ): EngineLoadDiagnostics =
        EngineLoadLog(File(context.filesDir, EngineLogDirectory.DIR_NAME))
}