// 由 `script/codegen/db_rpc_generate.dart` 生成，请勿手改。

/// 数据库 Rust API 的远端版本：签名与 `src/rust/api/database.dart` 一致，
/// 由 `breeze-server` 执行同一份 `breeze_core::db::repos`。
library;

import 'package:zephyr/network/server/db_rpc_client.dart';

Future<String> dbPluginConfigSave({
  required int handle,
  required String name,
  required String key,
  required String value,
}) => dbRpcText('db_plugin_config_save', handle, <String, Object?>{
  'name': name,
  'key': key,
  'value': value,
});

Future<String> dbPluginConfigLoad({
  required int handle,
  required String name,
  required String key,
  required String fallback,
}) => dbRpcText('db_plugin_config_load', handle, <String, Object?>{
  'name': name,
  'key': key,
  'fallback': fallback,
});

Future<int> dbBegin({required int handle, required bool write}) =>
    dbRpcInt('db_begin', handle, <String, Object?>{'write': write});

Future<void> dbCommit({required int tx}) =>
    dbRpcVoid('db_commit', tx, <String, Object?>{});

Future<void> dbRollback({required int tx}) =>
    dbRpcVoid('db_rollback', tx, <String, Object?>{});

Future<String?> dbFavoritesGetById({required int handle, required int id}) =>
    dbRpcOptionalText('db_favorites_get_by_id', handle, <String, Object?>{
      'id': id,
    });

Future<String?> dbFavoritesGetByKey({
  required int handle,
  required String uniqueKey,
}) => dbRpcOptionalText('db_favorites_get_by_key', handle, <String, Object?>{
  'uniqueKey': uniqueKey,
});

Future<String> dbFavoritesGetByKeys({
  required int handle,
  required List<String> uniqueKeys,
}) => dbRpcText('db_favorites_get_by_keys', handle, <String, Object?>{
  'uniqueKeys': uniqueKeys,
});

Future<String> dbFavoritesGetAll({required int handle}) =>
    dbRpcText('db_favorites_get_all', handle, <String, Object?>{});

Future<List<String>> dbFavoritesListKeysBySource({
  required int handle,
  required String source,
}) => dbRpcStrings(
  'db_favorites_list_keys_by_source',
  handle,
  <String, Object?>{'source': source},
);

Future<String> dbFavoritesListActive({required int handle}) =>
    dbRpcText('db_favorites_list_active', handle, <String, Object?>{});

Future<List<String>> dbFavoritesListActiveKeys({required int handle}) =>
    dbRpcStrings('db_favorites_list_active_keys', handle, <String, Object?>{});

Future<int> dbFavoritesCount({required int handle}) =>
    dbRpcInt('db_favorites_count', handle, <String, Object?>{});

Future<int> dbFavoritesPut({required int handle, required String recordJson}) =>
    dbRpcInt('db_favorites_put', handle, <String, Object?>{
      'recordJson': recordJson,
    });

Future<List<int>> dbFavoritesPutMany({
  required int handle,
  required String recordsJson,
}) => dbRpcInts('db_favorites_put_many', handle, <String, Object?>{
  'recordsJson': recordsJson,
});

Future<int> dbFavoritesMarkDeletedByKeys({
  required int handle,
  required List<String> uniqueKeys,
}) => dbRpcInt('db_favorites_mark_deleted_by_keys', handle, <String, Object?>{
  'uniqueKeys': uniqueKeys,
});

Future<int> dbFavoritesRemoveById({required int handle, required int id}) =>
    dbRpcInt('db_favorites_remove_by_id', handle, <String, Object?>{'id': id});

Future<int> dbFavoritesRemoveAll({required int handle}) =>
    dbRpcInt('db_favorites_remove_all', handle, <String, Object?>{});

Future<String?> dbHistoriesGetById({required int handle, required int id}) =>
    dbRpcOptionalText('db_histories_get_by_id', handle, <String, Object?>{
      'id': id,
    });

Future<String?> dbHistoriesGetByKey({
  required int handle,
  required String uniqueKey,
}) => dbRpcOptionalText('db_histories_get_by_key', handle, <String, Object?>{
  'uniqueKey': uniqueKey,
});

Future<String> dbHistoriesGetByKeys({
  required int handle,
  required List<String> uniqueKeys,
}) => dbRpcText('db_histories_get_by_keys', handle, <String, Object?>{
  'uniqueKeys': uniqueKeys,
});

Future<String> dbHistoriesGetAll({required int handle}) =>
    dbRpcText('db_histories_get_all', handle, <String, Object?>{});

Future<List<String>> dbHistoriesListKeysBySource({
  required int handle,
  required String source,
}) => dbRpcStrings(
  'db_histories_list_keys_by_source',
  handle,
  <String, Object?>{'source': source},
);

Future<String> dbHistoriesListActive({
  required int handle,
  required bool ascending,
  int? limit,
  int? offset,
}) => dbRpcText('db_histories_list_active', handle, <String, Object?>{
  'ascending': ascending,
  'limit': limit,
  'offset': offset,
});

Future<int> dbHistoriesCount({required int handle}) =>
    dbRpcInt('db_histories_count', handle, <String, Object?>{});

Future<int> dbHistoriesPut({required int handle, required String recordJson}) =>
    dbRpcInt('db_histories_put', handle, <String, Object?>{
      'recordJson': recordJson,
    });

Future<List<int>> dbHistoriesPutMany({
  required int handle,
  required String recordsJson,
}) => dbRpcInts('db_histories_put_many', handle, <String, Object?>{
  'recordsJson': recordsJson,
});

Future<int> dbHistoriesMarkDeletedByKeys({
  required int handle,
  required List<String> uniqueKeys,
}) => dbRpcInt('db_histories_mark_deleted_by_keys', handle, <String, Object?>{
  'uniqueKeys': uniqueKeys,
});

Future<int> dbHistoriesRemoveById({required int handle, required int id}) =>
    dbRpcInt('db_histories_remove_by_id', handle, <String, Object?>{'id': id});

Future<int> dbHistoriesRemoveAll({required int handle}) =>
    dbRpcInt('db_histories_remove_all', handle, <String, Object?>{});

Future<String?> dbDownloadsGetById({required int handle, required int id}) =>
    dbRpcOptionalText('db_downloads_get_by_id', handle, <String, Object?>{
      'id': id,
    });

Future<String?> dbDownloadsGetByKey({
  required int handle,
  required String uniqueKey,
}) => dbRpcOptionalText('db_downloads_get_by_key', handle, <String, Object?>{
  'uniqueKey': uniqueKey,
});

Future<String> dbDownloadsGetByKeys({
  required int handle,
  required List<String> uniqueKeys,
}) => dbRpcText('db_downloads_get_by_keys', handle, <String, Object?>{
  'uniqueKeys': uniqueKeys,
});

Future<String?> dbDownloadsGetChaptersJson({
  required int handle,
  required String uniqueKey,
}) => dbRpcOptionalText(
  'db_downloads_get_chapters_json',
  handle,
  <String, Object?>{'uniqueKey': uniqueKey},
);

Future<String?> dbDownloadsGetDetailJson({
  required int handle,
  required String uniqueKey,
}) => dbRpcOptionalText(
  'db_downloads_get_detail_json',
  handle,
  <String, Object?>{'uniqueKey': uniqueKey},
);

Future<String?> dbDownloadsGetChapterPayload({
  required int handle,
  required String uniqueKey,
}) => dbRpcOptionalText(
  'db_downloads_get_chapter_payload',
  handle,
  <String, Object?>{'uniqueKey': uniqueKey},
);

Future<String> dbDownloadsGetShelfByKeys({
  required int handle,
  required List<String> uniqueKeys,
}) => dbRpcText('db_downloads_get_shelf_by_keys', handle, <String, Object?>{
  'uniqueKeys': uniqueKeys,
});

Future<String?> dbDownloadsGetFirstByComicId({
  required int handle,
  required String comicId,
}) => dbRpcOptionalText(
  'db_downloads_get_first_by_comic_id',
  handle,
  <String, Object?>{'comicId': comicId},
);

Future<String> dbDownloadsGetAll({required int handle}) =>
    dbRpcText('db_downloads_get_all', handle, <String, Object?>{});

Future<List<String>> dbDownloadsListKeysBySource({
  required int handle,
  required String source,
}) => dbRpcStrings(
  'db_downloads_list_keys_by_source',
  handle,
  <String, Object?>{'source': source},
);

Future<String> dbDownloadsListActive({required int handle}) =>
    dbRpcText('db_downloads_list_active', handle, <String, Object?>{});

Future<int> dbDownloadsCount({required int handle}) =>
    dbRpcInt('db_downloads_count', handle, <String, Object?>{});

Future<int> dbDownloadsPut({required int handle, required String recordJson}) =>
    dbRpcInt('db_downloads_put', handle, <String, Object?>{
      'recordJson': recordJson,
    });

Future<List<int>> dbDownloadsPutMany({
  required int handle,
  required String recordsJson,
}) => dbRpcInts('db_downloads_put_many', handle, <String, Object?>{
  'recordsJson': recordsJson,
});

Future<int> dbDownloadsRemoveById({required int handle, required int id}) =>
    dbRpcInt('db_downloads_remove_by_id', handle, <String, Object?>{'id': id});

Future<int> dbDownloadsRemoveAll({required int handle}) =>
    dbRpcInt('db_downloads_remove_all', handle, <String, Object?>{});

Future<String?> dbFoldersGetById({required int handle, required int id}) =>
    dbRpcOptionalText('db_folders_get_by_id', handle, <String, Object?>{
      'id': id,
    });

Future<String?> dbFoldersGetByUniqueKey({
  required int handle,
  required String uniqueKey,
}) => dbRpcOptionalText(
  'db_folders_get_by_unique_key',
  handle,
  <String, Object?>{'uniqueKey': uniqueKey},
);

Future<String?> dbFoldersGetBySyncId({
  required int handle,
  required String syncId,
}) => dbRpcOptionalText('db_folders_get_by_sync_id', handle, <String, Object?>{
  'syncId': syncId,
});

Future<String> dbFoldersGetAll({required int handle}) =>
    dbRpcText('db_folders_get_all', handle, <String, Object?>{});

Future<String> dbFoldersListByType({
  required int handle,
  required String typeData,
  required bool ascending,
}) => dbRpcText('db_folders_list_by_type', handle, <String, Object?>{
  'typeData': typeData,
  'ascending': ascending,
});

Future<String> dbFoldersListChildren({
  required int handle,
  String? parentSyncId,
  required String typeData,
  required bool ascending,
}) => dbRpcText('db_folders_list_children', handle, <String, Object?>{
  'parentSyncId': parentSyncId,
  'typeData': typeData,
  'ascending': ascending,
});

Future<String> dbFoldersListActiveByType({
  required int handle,
  required String typeData,
  required bool ascending,
}) => dbRpcText('db_folders_list_active_by_type', handle, <String, Object?>{
  'typeData': typeData,
  'ascending': ascending,
});

Future<String> dbFoldersListActiveChildren({
  required int handle,
  String? parentSyncId,
  required String typeData,
  required bool ascending,
}) => dbRpcText('db_folders_list_active_children', handle, <String, Object?>{
  'parentSyncId': parentSyncId,
  'typeData': typeData,
  'ascending': ascending,
});

Future<String> dbFoldersListBySyncIds({
  required int handle,
  required List<String> syncIds,
}) => dbRpcText('db_folders_list_by_sync_ids', handle, <String, Object?>{
  'syncIds': syncIds,
});

Future<int> dbFoldersCount({required int handle}) =>
    dbRpcInt('db_folders_count', handle, <String, Object?>{});

Future<int> dbFoldersPut({required int handle, required String recordJson}) =>
    dbRpcInt('db_folders_put', handle, <String, Object?>{
      'recordJson': recordJson,
    });

Future<List<int>> dbFoldersPutMany({
  required int handle,
  required String recordsJson,
}) => dbRpcInts('db_folders_put_many', handle, <String, Object?>{
  'recordsJson': recordsJson,
});

Future<int> dbFoldersRemoveById({required int handle, required int id}) =>
    dbRpcInt('db_folders_remove_by_id', handle, <String, Object?>{'id': id});

Future<int> dbFoldersRemoveByType({
  required int handle,
  required String typeData,
}) => dbRpcInt('db_folders_remove_by_type', handle, <String, Object?>{
  'typeData': typeData,
});

Future<int> dbFoldersRemoveAll({required int handle}) =>
    dbRpcInt('db_folders_remove_all', handle, <String, Object?>{});

Future<String?> dbLinksGetById({required int handle, required int id}) =>
    dbRpcOptionalText('db_links_get_by_id', handle, <String, Object?>{
      'id': id,
    });

Future<String?> dbLinksGetByUniqueKey({
  required int handle,
  required String uniqueKey,
}) => dbRpcOptionalText('db_links_get_by_unique_key', handle, <String, Object?>{
  'uniqueKey': uniqueKey,
});

Future<String> dbLinksGetAll({required int handle}) =>
    dbRpcText('db_links_get_all', handle, <String, Object?>{});

Future<String> dbLinksListByType({
  required int handle,
  required String typeData,
  required bool ascending,
}) => dbRpcText('db_links_list_by_type', handle, <String, Object?>{
  'typeData': typeData,
  'ascending': ascending,
});

Future<String> dbLinksListByFolder({
  required int handle,
  String? folderSyncId,
  required String typeData,
  required bool ascending,
}) => dbRpcText('db_links_list_by_folder', handle, <String, Object?>{
  'folderSyncId': folderSyncId,
  'typeData': typeData,
  'ascending': ascending,
});

Future<String> dbLinksListActiveByType({
  required int handle,
  required String typeData,
  required bool ascending,
}) => dbRpcText('db_links_list_active_by_type', handle, <String, Object?>{
  'typeData': typeData,
  'ascending': ascending,
});

Future<String> dbLinksListActiveByFolder({
  required int handle,
  String? folderSyncId,
  required String typeData,
  required bool ascending,
}) => dbRpcText('db_links_list_active_by_folder', handle, <String, Object?>{
  'folderSyncId': folderSyncId,
  'typeData': typeData,
  'ascending': ascending,
});

Future<String> dbLinksListShelfLinks({
  required int handle,
  required String typeData,
  String? folderSyncId,
  required bool allFolders,
  required String sort,
  required int offset,
  required int limit,
}) => dbRpcText('db_links_list_shelf_links', handle, <String, Object?>{
  'typeData': typeData,
  'folderSyncId': folderSyncId,
  'allFolders': allFolders,
  'sort': sort,
  'offset': offset,
  'limit': limit,
});

Future<String> dbLinksCountActiveByFolder({
  required int handle,
  required String typeData,
  required List<String> sources,
}) => dbRpcText('db_links_count_active_by_folder', handle, <String, Object?>{
  'typeData': typeData,
  'sources': sources,
});

Future<String> dbLinksLatestComicKeyByFolder({
  required int handle,
  required String typeData,
  required List<String> sources,
}) => dbRpcText(
  'db_links_latest_comic_key_by_folder',
  handle,
  <String, Object?>{'typeData': typeData, 'sources': sources},
);

Future<String> dbLinksListActiveByComic({
  required int handle,
  required String comicUniqueKey,
  required String typeData,
}) => dbRpcText('db_links_list_active_by_comic', handle, <String, Object?>{
  'comicUniqueKey': comicUniqueKey,
  'typeData': typeData,
});

Future<String> dbLinksListByComic({
  required int handle,
  required String comicUniqueKey,
  String? typeData,
}) => dbRpcText('db_links_list_by_comic', handle, <String, Object?>{
  'comicUniqueKey': comicUniqueKey,
  'typeData': typeData,
});

Future<String> dbLinksListByFolderSyncIds({
  required int handle,
  required List<String> syncIds,
  String? typeData,
}) => dbRpcText('db_links_list_by_folder_sync_ids', handle, <String, Object?>{
  'syncIds': syncIds,
  'typeData': typeData,
});

Future<int> dbLinksCount({required int handle}) =>
    dbRpcInt('db_links_count', handle, <String, Object?>{});

Future<int> dbLinksPut({required int handle, required String recordJson}) =>
    dbRpcInt('db_links_put', handle, <String, Object?>{
      'recordJson': recordJson,
    });

Future<List<int>> dbLinksPutMany({
  required int handle,
  required String recordsJson,
}) => dbRpcInts('db_links_put_many', handle, <String, Object?>{
  'recordsJson': recordsJson,
});

Future<int> dbLinksRemoveById({required int handle, required int id}) =>
    dbRpcInt('db_links_remove_by_id', handle, <String, Object?>{'id': id});

Future<int> dbLinksRemoveByType({
  required int handle,
  required String typeData,
}) => dbRpcInt('db_links_remove_by_type', handle, <String, Object?>{
  'typeData': typeData,
});

Future<int> dbLinksRemoveAll({required int handle}) =>
    dbRpcInt('db_links_remove_all', handle, <String, Object?>{});

Future<String?> dbFollowsGetById({required int handle, required int id}) =>
    dbRpcOptionalText('db_follows_get_by_id', handle, <String, Object?>{
      'id': id,
    });

Future<String?> dbFollowsGetByKey({
  required int handle,
  required String uniqueKey,
}) => dbRpcOptionalText('db_follows_get_by_key', handle, <String, Object?>{
  'uniqueKey': uniqueKey,
});

Future<String> dbFollowsGetAll({required int handle}) =>
    dbRpcText('db_follows_get_all', handle, <String, Object?>{});

Future<String> dbFollowsListActive({required int handle}) =>
    dbRpcText('db_follows_list_active', handle, <String, Object?>{});

Future<int> dbFollowsCount({required int handle}) =>
    dbRpcInt('db_follows_count', handle, <String, Object?>{});

Future<int> dbFollowsPut({required int handle, required String recordJson}) =>
    dbRpcInt('db_follows_put', handle, <String, Object?>{
      'recordJson': recordJson,
    });

Future<List<int>> dbFollowsPutMany({
  required int handle,
  required String recordsJson,
}) => dbRpcInts('db_follows_put_many', handle, <String, Object?>{
  'recordsJson': recordsJson,
});

Future<int> dbFollowsRemoveAll({required int handle}) =>
    dbRpcInt('db_follows_remove_all', handle, <String, Object?>{});

Future<String?> dbSearchSubscriptionsGetById({
  required int handle,
  required int id,
}) => dbRpcOptionalText(
  'db_search_subscriptions_get_by_id',
  handle,
  <String, Object?>{'id': id},
);

Future<String?> dbSearchSubscriptionsGetByKey({
  required int handle,
  required String uniqueKey,
}) => dbRpcOptionalText(
  'db_search_subscriptions_get_by_key',
  handle,
  <String, Object?>{'uniqueKey': uniqueKey},
);

Future<String> dbSearchSubscriptionsGetAll({required int handle}) =>
    dbRpcText('db_search_subscriptions_get_all', handle, <String, Object?>{});

Future<String> dbSearchSubscriptionsListActive({required int handle}) =>
    dbRpcText(
      'db_search_subscriptions_list_active',
      handle,
      <String, Object?>{},
    );

Future<int> dbSearchSubscriptionsCount({required int handle}) =>
    dbRpcInt('db_search_subscriptions_count', handle, <String, Object?>{});

Future<int> dbSearchSubscriptionsPut({
  required int handle,
  required String recordJson,
}) => dbRpcInt('db_search_subscriptions_put', handle, <String, Object?>{
  'recordJson': recordJson,
});

Future<List<int>> dbSearchSubscriptionsPutMany({
  required int handle,
  required String recordsJson,
}) => dbRpcInts('db_search_subscriptions_put_many', handle, <String, Object?>{
  'recordsJson': recordsJson,
});

Future<int> dbSearchSubscriptionsRemoveAll({required int handle}) =>
    dbRpcInt('db_search_subscriptions_remove_all', handle, <String, Object?>{});

Future<String?> dbReadPreferencesGetByKey({
  required int handle,
  required String uniqueKey,
}) => dbRpcOptionalText(
  'db_read_preferences_get_by_key',
  handle,
  <String, Object?>{'uniqueKey': uniqueKey},
);

Future<String> dbReadPreferencesGetAll({required int handle}) =>
    dbRpcText('db_read_preferences_get_all', handle, <String, Object?>{});

Future<String> dbReadPreferencesListActive({required int handle}) =>
    dbRpcText('db_read_preferences_list_active', handle, <String, Object?>{});

Future<int> dbReadPreferencesCount({required int handle}) =>
    dbRpcInt('db_read_preferences_count', handle, <String, Object?>{});

Future<int> dbReadPreferencesPut({
  required int handle,
  required String recordJson,
}) => dbRpcInt('db_read_preferences_put', handle, <String, Object?>{
  'recordJson': recordJson,
});

Future<List<int>> dbReadPreferencesPutMany({
  required int handle,
  required String recordsJson,
}) => dbRpcInts('db_read_preferences_put_many', handle, <String, Object?>{
  'recordsJson': recordsJson,
});

Future<int> dbReadPreferencesRemoveAll({required int handle}) =>
    dbRpcInt('db_read_preferences_remove_all', handle, <String, Object?>{});

Future<String?> dbReadChaptersGetByKey({
  required int handle,
  required String uniqueKey,
}) => dbRpcOptionalText(
  'db_read_chapters_get_by_key',
  handle,
  <String, Object?>{'uniqueKey': uniqueKey},
);

Future<String> dbReadChaptersListByComic({
  required int handle,
  required String source,
  required String comicId,
}) => dbRpcText('db_read_chapters_list_by_comic', handle, <String, Object?>{
  'source': source,
  'comicId': comicId,
});

Future<String> dbReadChaptersGetAll({required int handle}) =>
    dbRpcText('db_read_chapters_get_all', handle, <String, Object?>{});

Future<int> dbReadChaptersCount({required int handle}) =>
    dbRpcInt('db_read_chapters_count', handle, <String, Object?>{});

Future<int> dbReadChaptersPut({
  required int handle,
  required String recordJson,
}) => dbRpcInt('db_read_chapters_put', handle, <String, Object?>{
  'recordJson': recordJson,
});

Future<List<int>> dbReadChaptersPutMany({
  required int handle,
  required String recordsJson,
}) => dbRpcInts('db_read_chapters_put_many', handle, <String, Object?>{
  'recordsJson': recordsJson,
});

Future<int> dbReadChaptersRemoveAll({required int handle}) =>
    dbRpcInt('db_read_chapters_remove_all', handle, <String, Object?>{});

Future<String?> dbBookmarksGetById({required int handle, required int id}) =>
    dbRpcOptionalText('db_bookmarks_get_by_id', handle, <String, Object?>{
      'id': id,
    });

Future<String?> dbBookmarksGetByKey({
  required int handle,
  required String uniqueKey,
}) => dbRpcOptionalText('db_bookmarks_get_by_key', handle, <String, Object?>{
  'uniqueKey': uniqueKey,
});

Future<String> dbBookmarksGetAll({required int handle}) =>
    dbRpcText('db_bookmarks_get_all', handle, <String, Object?>{});

Future<int> dbBookmarksCount({required int handle}) =>
    dbRpcInt('db_bookmarks_count', handle, <String, Object?>{});

Future<int> dbBookmarksPut({required int handle, required String recordJson}) =>
    dbRpcInt('db_bookmarks_put', handle, <String, Object?>{
      'recordJson': recordJson,
    });

Future<int> dbBookmarksRemoveById({required int handle, required int id}) =>
    dbRpcInt('db_bookmarks_remove_by_id', handle, <String, Object?>{'id': id});

Future<int> dbBookmarksRemoveAll({required int handle}) =>
    dbRpcInt('db_bookmarks_remove_all', handle, <String, Object?>{});

Future<String?> dbDownloadTasksGetById({
  required int handle,
  required int id,
}) => dbRpcOptionalText(
  'db_download_tasks_get_by_id',
  handle,
  <String, Object?>{'id': id},
);

Future<String> dbDownloadTasksGetAll({required int handle}) =>
    dbRpcText('db_download_tasks_get_all', handle, <String, Object?>{});

Future<String> dbDownloadTasksListIncomplete({required int handle}) =>
    dbRpcText('db_download_tasks_list_incomplete', handle, <String, Object?>{});

Future<String> dbDownloadTasksListCompleted({required int handle}) =>
    dbRpcText('db_download_tasks_list_completed', handle, <String, Object?>{});

Future<String> dbDownloadTasksListByComicId({
  required int handle,
  required String comicId,
}) => dbRpcText('db_download_tasks_list_by_comic_id', handle, <String, Object?>{
  'comicId': comicId,
});

Future<int> dbDownloadTasksCount({required int handle}) =>
    dbRpcInt('db_download_tasks_count', handle, <String, Object?>{});

Future<int> dbDownloadTasksCountIncomplete({required int handle}) =>
    dbRpcInt('db_download_tasks_count_incomplete', handle, <String, Object?>{});

Future<int> dbDownloadTasksPut({
  required int handle,
  required String recordJson,
}) => dbRpcInt('db_download_tasks_put', handle, <String, Object?>{
  'recordJson': recordJson,
});

Future<List<int>> dbDownloadTasksPutMany({
  required int handle,
  required String recordsJson,
}) => dbRpcInts('db_download_tasks_put_many', handle, <String, Object?>{
  'recordsJson': recordsJson,
});

Future<int> dbDownloadTasksRemoveById({required int handle, required int id}) =>
    dbRpcInt('db_download_tasks_remove_by_id', handle, <String, Object?>{
      'id': id,
    });

Future<int> dbDownloadTasksRemoveByIds({
  required int handle,
  required List<int> ids,
}) => dbRpcInt('db_download_tasks_remove_by_ids', handle, <String, Object?>{
  'ids': ids,
});

Future<int> dbDownloadTasksRemoveAll({required int handle}) =>
    dbRpcInt('db_download_tasks_remove_all', handle, <String, Object?>{});

Future<int> dbDownloadTasksSaveDownloadRecordWithRootLink({
  required int handle,
  required String recordJson,
  required String linkUniqueKey,
  required String linkComicKey,
  required String deviceId,
}) => dbRpcInt(
  'db_download_tasks_save_download_record_with_root_link',
  handle,
  <String, Object?>{
    'recordJson': recordJson,
    'linkUniqueKey': linkUniqueKey,
    'linkComicKey': linkComicKey,
    'deviceId': deviceId,
  },
);

Future<String> dbPluginsListInfos({required int handle}) =>
    dbRpcText('db_plugins_list_infos', handle, <String, Object?>{});

Future<String> dbPluginsListInfosWithScripts({required int handle}) =>
    dbRpcText(
      'db_plugins_list_infos_with_scripts',
      handle,
      <String, Object?>{},
    );

Future<String?> dbPluginsGetInfoById({required int handle, required int id}) =>
    dbRpcOptionalText('db_plugins_get_info_by_id', handle, <String, Object?>{
      'id': id,
    });

Future<String?> dbPluginsGetInfoByUuid({
  required int handle,
  required String uuid,
}) => dbRpcOptionalText(
  'db_plugins_get_info_by_uuid',
  handle,
  <String, Object?>{'uuid': uuid},
);

Future<String?> dbPluginsGetInfoWithScriptByUuid({
  required int handle,
  required String uuid,
}) => dbRpcOptionalText(
  'db_plugins_get_info_with_script_by_uuid',
  handle,
  <String, Object?>{'uuid': uuid},
);

Future<String> dbPluginsGetScriptByUuid({
  required int handle,
  required String uuid,
}) => dbRpcText('db_plugins_get_script_by_uuid', handle, <String, Object?>{
  'uuid': uuid,
});

Future<String> dbPluginsGetScriptRevisionByUuid({
  required int handle,
  required String uuid,
}) => dbRpcText(
  'db_plugins_get_script_revision_by_uuid',
  handle,
  <String, Object?>{'uuid': uuid},
);

Future<String> dbPluginsListDeletedInfos({required int handle}) =>
    dbRpcText('db_plugins_list_deleted_infos', handle, <String, Object?>{});

Future<int> dbPluginsPutInfo({
  required int handle,
  required String recordJson,
}) => dbRpcInt('db_plugins_put_info', handle, <String, Object?>{
  'recordJson': recordJson,
});

Future<int> dbPluginsPutInfoWithScript({
  required int handle,
  required String recordJson,
}) => dbRpcInt('db_plugins_put_info_with_script', handle, <String, Object?>{
  'recordJson': recordJson,
});

Future<List<int>> dbPluginsPutInfos({
  required int handle,
  required String recordsJson,
}) => dbRpcInts('db_plugins_put_infos', handle, <String, Object?>{
  'recordsJson': recordsJson,
});

Future<List<int>> dbPluginsPutInfosWithScripts({
  required int handle,
  required String recordsJson,
}) => dbRpcInts('db_plugins_put_infos_with_scripts', handle, <String, Object?>{
  'recordsJson': recordsJson,
});

Future<int> dbPluginsPutScript({
  required int handle,
  required String uuid,
  required String originScript,
}) => dbRpcInt('db_plugins_put_script', handle, <String, Object?>{
  'uuid': uuid,
  'originScript': originScript,
});

Future<int> dbPluginsRemoveScriptByUuid({
  required int handle,
  required String uuid,
}) => dbRpcInt('db_plugins_remove_script_by_uuid', handle, <String, Object?>{
  'uuid': uuid,
});

Future<int> dbPluginsRemoveInfoById({required int handle, required int id}) =>
    dbRpcInt('db_plugins_remove_info_by_id', handle, <String, Object?>{
      'id': id,
    });

Future<int> dbPluginsRemoveInfosByIds({
  required int handle,
  required List<int> ids,
}) => dbRpcInt('db_plugins_remove_infos_by_ids', handle, <String, Object?>{
  'ids': ids,
});

Future<int> dbPluginsRemoveAllInfos({required int handle}) =>
    dbRpcInt('db_plugins_remove_all_infos', handle, <String, Object?>{});

Future<String> dbPluginsListConfigs({required int handle}) =>
    dbRpcText('db_plugins_list_configs', handle, <String, Object?>{});

Future<String?> dbPluginsGetConfigById({
  required int handle,
  required int id,
}) => dbRpcOptionalText(
  'db_plugins_get_config_by_id',
  handle,
  <String, Object?>{'id': id},
);

Future<String?> dbPluginsGetConfigByName({
  required int handle,
  required String name,
}) => dbRpcOptionalText(
  'db_plugins_get_config_by_name',
  handle,
  <String, Object?>{'name': name},
);

Future<int> dbPluginsPutConfig({
  required int handle,
  required String recordJson,
}) => dbRpcInt('db_plugins_put_config', handle, <String, Object?>{
  'recordJson': recordJson,
});

Future<List<int>> dbPluginsPutConfigs({
  required int handle,
  required String recordsJson,
}) => dbRpcInts('db_plugins_put_configs', handle, <String, Object?>{
  'recordsJson': recordsJson,
});

Future<int> dbPluginsRemoveConfigByIds({
  required int handle,
  required List<int> ids,
}) => dbRpcInt('db_plugins_remove_config_by_ids', handle, <String, Object?>{
  'ids': ids,
});

Future<int> dbPluginsRemoveConfigByName({
  required int handle,
  required String name,
}) => dbRpcInt('db_plugins_remove_config_by_name', handle, <String, Object?>{
  'name': name,
});

Future<int> dbPluginsRemoveAllConfigs({required int handle}) =>
    dbRpcInt('db_plugins_remove_all_configs', handle, <String, Object?>{});

Future<String?> dbUserSettingsGet({required int handle}) =>
    dbRpcOptionalText('db_user_settings_get', handle, <String, Object?>{});

Future<void> dbUserSettingsPut({
  required int handle,
  required String recordJson,
}) => dbRpcVoid('db_user_settings_put', handle, <String, Object?>{
  'recordJson': recordJson,
});

Future<String?> dbUserSettingsGetGlobalData({required int handle}) =>
    dbRpcOptionalText(
      'db_user_settings_get_global_data',
      handle,
      <String, Object?>{},
    );

Future<void> dbUserSettingsPutGlobalData({
  required int handle,
  required String data,
}) => dbRpcVoid('db_user_settings_put_global_data', handle, <String, Object?>{
  'data': data,
});

Future<String> dbLegacyListBikaHistories({required int handle}) =>
    dbRpcText('db_legacy_list_bika_histories', handle, <String, Object?>{});

Future<String> dbLegacyListBikaDownloads({required int handle}) =>
    dbRpcText('db_legacy_list_bika_downloads', handle, <String, Object?>{});

Future<String> dbLegacyListJmFavorites({required int handle}) =>
    dbRpcText('db_legacy_list_jm_favorites', handle, <String, Object?>{});

Future<String> dbLegacyListJmHistories({required int handle}) =>
    dbRpcText('db_legacy_list_jm_histories', handle, <String, Object?>{});

Future<String> dbLegacyListJmDownloads({required int handle}) =>
    dbRpcText('db_legacy_list_jm_downloads', handle, <String, Object?>{});

Future<int> dbLegacyClearBikaHistories({required int handle}) =>
    dbRpcInt('db_legacy_clear_bika_histories', handle, <String, Object?>{});

Future<int> dbLegacyClearBikaDownloads({required int handle}) =>
    dbRpcInt('db_legacy_clear_bika_downloads', handle, <String, Object?>{});

Future<int> dbLegacyClearJmFavorites({required int handle}) =>
    dbRpcInt('db_legacy_clear_jm_favorites', handle, <String, Object?>{});

Future<int> dbLegacyClearJmHistories({required int handle}) =>
    dbRpcInt('db_legacy_clear_jm_histories', handle, <String, Object?>{});

Future<int> dbLegacyClearJmDownloads({required int handle}) =>
    dbRpcInt('db_legacy_clear_jm_downloads', handle, <String, Object?>{});

Future<int> dbLegacyRestoreBikaHistories({
  required int handle,
  required String recordsJson,
}) => dbRpcInt('db_legacy_restore_bika_histories', handle, <String, Object?>{
  'recordsJson': recordsJson,
});

Future<int> dbLegacyRestoreBikaDownloads({
  required int handle,
  required String recordsJson,
}) => dbRpcInt('db_legacy_restore_bika_downloads', handle, <String, Object?>{
  'recordsJson': recordsJson,
});

Future<int> dbLegacyRestoreJmFavorites({
  required int handle,
  required String recordsJson,
}) => dbRpcInt('db_legacy_restore_jm_favorites', handle, <String, Object?>{
  'recordsJson': recordsJson,
});

Future<int> dbLegacyRestoreJmHistories({
  required int handle,
  required String recordsJson,
}) => dbRpcInt('db_legacy_restore_jm_histories', handle, <String, Object?>{
  'recordsJson': recordsJson,
});

Future<int> dbLegacyRestoreJmDownloads({
  required int handle,
  required String recordsJson,
}) => dbRpcInt('db_legacy_restore_jm_downloads', handle, <String, Object?>{
  'recordsJson': recordsJson,
});

Future<void> dbReplaceSyncedComicData({
  required int handle,
  required String payloadJson,
}) => dbRpcVoid('db_replace_synced_comic_data', handle, <String, Object?>{
  'payloadJson': payloadJson,
});

Future<String> dbCollectAllDataJson({
  required int handle,
  required bool removeIds,
  required bool includeDownloadFolders,
  String? userSettingJson,
}) => dbRpcText('db_collect_all_data_json', handle, <String, Object?>{
  'removeIds': removeIds,
  'includeDownloadFolders': includeDownloadFolders,
  'userSettingJson': userSettingJson,
});

Future<String?> dbRestoreBackupData({
  required int handle,
  String? dataJson,
  required bool includeDownloads,
  required String deviceId,
}) => dbRpcOptionalText('db_restore_backup_data', handle, <String, Object?>{
  'dataJson': dataJson,
  'includeDownloads': includeDownloads,
  'deviceId': deviceId,
});
