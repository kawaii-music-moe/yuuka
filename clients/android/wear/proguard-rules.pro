# kotlinx.serialization（時計）: @Serializable クラスの生成シリアライザを保持する。
-keepattributes *Annotation*, InnerClasses
-dontnote kotlinx.serialization.**
-keepclassmembers @kotlinx.serialization.Serializable class moe.kawaiimusic.agentdesk.** {
    *** Companion;
    kotlinx.serialization.KSerializer serializer(...);
}
-keepclasseswithmembers class moe.kawaiimusic.agentdesk.** {
    kotlinx.serialization.KSerializer serializer(...);
}
