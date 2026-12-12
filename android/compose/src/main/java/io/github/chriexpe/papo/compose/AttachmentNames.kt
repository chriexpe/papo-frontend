package io.github.chriexpe.papo.compose

/** A file name's extension, without the dot; empty when it has none (a leading dot is a name). */
internal fun attachmentExtension(name: String): String =
    name.substringAfterLast('.', "").takeIf { name.lastIndexOf('.') > 0 }.orEmpty()

/** A file name without its extension. */
internal fun attachmentStem(name: String): String =
    if (attachmentExtension(name).isEmpty()) name else name.substringBeforeLast('.')

/** Whether [name] can be an attachment's name: not blank, no path parts or control characters. */
internal fun validAttachmentName(name: String): Boolean =
    name.isNotBlank() &&
        name != "." &&
        name != ".." &&
        name.toByteArray(Charsets.UTF_8).size <= 255 &&
        name.none { it.isISOControl() || it == '/' || it == '\\' }
