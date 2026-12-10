package io.github.chriexpe.papo.compose

import com.papo.sdk.generated.FfiBlock
import com.papo.sdk.generated.FfiInline

/**
 * Copy/open menus consume shared admitted links; they never scan literal code or hidden spoilers.
 */
internal fun sdkMessageLinks(blocks: List<FfiBlock>): List<String> = buildSet {
    fun inlines(nodes: List<FfiInline>) {
        nodes.forEach { node -> if (node is FfiInline.Text) node.link?.let(::add) }
    }
    fun visit(nodes: List<FfiBlock>) {
        nodes.forEach { block ->
            when (block) {
                is FfiBlock.Paragraph -> inlines(block.inlines)
                is FfiBlock.Heading -> inlines(block.inlines)
                is FfiBlock.Quote -> visit(block.blocks)
                is FfiBlock.ListBlock -> block.items.forEach { visit(it.blocks) }
                is FfiBlock.Table ->
                    (listOf(block.header) + block.rows).forEach { row ->
                        row.cells.forEach { inlines(it.inlines) }
                    }
                else -> Unit
            }
        }
    }
    visit(blocks)
}
    .toList()
