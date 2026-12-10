package io.github.chriexpe.papo.compose

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.Image
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.Close
import androidx.compose.material.icons.outlined.Search
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.unit.dp
import dev.chrisbanes.haze.hazeSource

/** The original native channel/direct list consumes explicit sample display data. */
@Composable
internal fun SdkExploreList(
    direct: Boolean,
    onOpen: (ExploreChannel) -> Unit,
    onUnavailable: () -> Unit,
) {
    val dimensions = LocalUiDimensions.current
    var query by
        rememberSaveable(stateSaver = TextFieldValue.Saver) {
            mutableStateOf(TextFieldValue())
        }
    val focus = LocalFocusManager.current
    val keyboard = LocalSoftwareKeyboardController.current
    fun dismissSearch() {
        focus.clearFocus()
        keyboard?.hide()
    }
    BackHandler(query.text.isNotBlank()) {
        query = TextFieldValue()
        dismissSearch()
    }
    Column(Modifier.fillMaxSize().statusBarsPadding().imePadding()) {
        Row(
            Modifier.fillMaxWidth()
                .padding(horizontal = dimensions.screenPadding)
                .padding(top = 8.dp, bottom = 8.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(dimensions.contentGap),
        ) {
            NativeServerHeader(
                "Papo",
                showSettings = true,
                onInfo = onUnavailable,
                onSettings = onUnavailable,
                icon = {
                    Image(
                        painterResource(R.mipmap.ic_launcher),
                        null,
                        Modifier.size(dimensions.headerIcon)
                            .clip(RoundedCornerShape(16.dp))
                            .testTag("server-icon")
                            .semantics {
                                contentDescription = ui(R.string.label_1_s_server_icon, "Papo")
                                stateDescription = ui(R.string.icon_loaded)
                            },
                        contentScale = ContentScale.Crop,
                    )
                },
                modifier = Modifier.weight(1f),
            )
            GlassPill(Modifier.size(dimensions.headerHeight), radius = 20) {
                Box(
                    Modifier.fillMaxSize()
                        .clickable(
                            onClickLabel = ui(R.string.client_settings),
                            onClick = onUnavailable,
                        )
                        .testTag("account-settings")
                        .semantics { contentDescription = ui(R.string.client_settings) }
                        .padding(4.dp),
                    contentAlignment = Alignment.Center,
                ) {
                    ExploreAvatar(
                        "Christian",
                        false,
                        Modifier.fillMaxSize(),
                        RoundedCornerShape(16.dp),
                    )
                }
            }
        }
        OutlinedTextField(
            query,
            { query = it },
            placeholder = { Text(ui(R.string.search_channels_people_messages)) },
            leadingIcon = { Icon(Icons.Outlined.Search, null) },
            trailingIcon =
                if (query.text.isNotEmpty())
                    ({
                        IconButton(onClick = { query = TextFieldValue() }) {
                            Icon(Icons.Outlined.Close, ui(R.string.clear_search))
                        }
                    })
                else null,
            singleLine = true,
            shape = RoundedCornerShape(24.dp),
            keyboardOptions = KeyboardOptions(imeAction = ImeAction.Search),
            keyboardActions = KeyboardActions(onSearch = { dismissSearch() }),
            modifier =
                Modifier.fillMaxWidth()
                    .padding(horizontal = dimensions.screenPadding, vertical = 8.dp)
                    .testTag("global-search"),
        )
        LazyColumn(
            Modifier.weight(1f).hazeSource(LocalHaze.current).testTag("explore-channel-list"),
            contentPadding = PaddingValues(start = 12.dp, end = 12.dp, bottom = 128.dp),
        ) {
            if (query.text.isNotBlank())
                item {
                    Text(
                        ui(R.string.sdk_explore_search_gap),
                        Modifier.padding(20.dp),
                        color = MaterialTheme.colorScheme.error,
                    )
                }
            else if (direct) {
                item { SdkSearchHeading(ui(R.string.direct_messages)) }
                items(exploreChannels.filter { it.direct }, key = { it.id }) { channel ->
                    NativeDirectRow(
                        "Ana",
                        null,
                        true,
                        Color(0xFF67B989),
                        avatar = { ExploreAvatar("Ana", true, it, CircleShape) },
                        onOpen = { onOpen(channel) },
                        onProfile = onUnavailable,
                        onOptions = onUnavailable,
                        tag = "explore-dm-ana",
                    )
                }
            } else
                items(exploreChannels.filterNot { it.direct }, key = { it.id }) { channel ->
                    if (channel.category) SdkSearchHeading(channel.name.uppercase())
                    else
                        Box(Modifier.testTag("explore-channel-${channel.key}")) {
                            NativeChannelRow(
                                channel.name,
                                channel.topic,
                                channel.voice,
                                false,
                                if (channel.key == "design") "2" else null,
                                channel.key == "design",
                                onOpen = { onOpen(channel) },
                                onSettings = onUnavailable,
                            )
                        }
                }
        }
    }
}
