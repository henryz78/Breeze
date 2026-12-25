// 由 `script/codegen/db_rpc_generate.dart` 生成，请勿手改。
//
// 函数体与 `rust/src/api/database.rs`（App 的 FRB API）逐一对应。

use anyhow::{Result, bail};
use breeze_core::db::{plugin_config, repos};

use super::db_rpc::{RpcArgs, RpcOutput};

/// 在 `handle` 指向的连接（主连接或事务）上执行一个仓库函数。
pub(super) fn dispatch(name: &str, handle: i64, args: &mut RpcArgs) -> Result<RpcOutput> {
    match name {
        "db_plugin_config_save" => {
            let name: String = args.take("name")?;
            let key: String = args.take("key")?;
            let value: String = args.take("value")?;
            let result: Result<String> = (move || {
                plugin_config::save_value(handle, &name, &key, &value)?;
                Ok(plugin_config::save_response_string())
            })();
            Ok(RpcOutput::text(result?))
        }
        "db_plugin_config_load" => {
            let name: String = args.take("name")?;
            let key: String = args.take("key")?;
            let fallback: String = args.take("fallback")?;
            let result: Result<String> = (move || {
                let value = plugin_config::load_value(handle, &name, &key, &fallback)?;
                Ok(plugin_config::load_response_string(value))
            })();
            Ok(RpcOutput::text(result?))
        }
        "db_favorites_get_by_id" => {
            let id: i64 = args.take("id")?;
            let result: Result<Option<String>> =
                (move || Ok(repos::record_json(repos::favorites::get_by_id(handle, id)?)))();
            Ok(RpcOutput::optional_text(result?))
        }
        "db_favorites_get_by_key" => {
            let unique_key: String = args.take("uniqueKey")?;
            let result: Result<Option<String>> = (move || {
                Ok(repos::record_json(repos::favorites::get_by_key(
                    handle,
                    &unique_key,
                )?))
            })();
            Ok(RpcOutput::optional_text(result?))
        }
        "db_favorites_get_by_keys" => {
            let unique_keys: Vec<String> = args.take("uniqueKeys")?;
            let result: Result<String> = (move || {
                Ok(repos::records_json(repos::favorites::get_by_keys(
                    handle,
                    &unique_keys,
                )?))
            })();
            Ok(RpcOutput::text(result?))
        }
        "db_favorites_get_all" => {
            let result: Result<String> =
                (move || Ok(repos::records_json(repos::favorites::get_all(handle)?)))();
            Ok(RpcOutput::text(result?))
        }
        "db_favorites_list_keys_by_source" => {
            let source: String = args.take("source")?;
            let result: Result<Vec<String>> =
                (move || repos::favorites::list_keys_by_source(handle, &source))();
            Ok(RpcOutput::json(result?)?)
        }
        "db_favorites_list_active" => {
            let result: Result<String> =
                (move || Ok(repos::records_json(repos::favorites::list_active(handle)?)))();
            Ok(RpcOutput::text(result?))
        }
        "db_favorites_list_active_keys" => {
            let result: Result<Vec<String>> =
                (move || repos::favorites::list_active_keys(handle))();
            Ok(RpcOutput::json(result?)?)
        }
        "db_favorites_count" => {
            let result: Result<i64> = (move || repos::favorites::count(handle))();
            Ok(RpcOutput::json(result?)?)
        }
        "db_favorites_put" => {
            let record_json: String = args.take("recordJson")?;
            let result: Result<i64> = (move || {
                let record = repos::parse_value(&record_json)?;
                repos::favorites::put(handle, &record)
            })();
            Ok(RpcOutput::json(result?)?)
        }
        "db_favorites_put_many" => {
            let records_json: String = args.take("recordsJson")?;
            let result: Result<Vec<i64>> = (move || {
                let records = repos::parse_records(&records_json)?;
                repos::favorites::put_many(handle, &records)
            })();
            Ok(RpcOutput::json(result?)?)
        }
        "db_favorites_mark_deleted_by_keys" => {
            let unique_keys: Vec<String> = args.take("uniqueKeys")?;
            let result: Result<i64> =
                (move || repos::favorites::mark_deleted_by_keys(handle, &unique_keys))();
            Ok(RpcOutput::json(result?)?)
        }
        "db_favorites_remove_by_id" => {
            let id: i64 = args.take("id")?;
            let result: Result<i64> =
                (move || Ok(repos::favorites::remove_by_id(handle, id)? as i64))();
            Ok(RpcOutput::json(result?)?)
        }
        "db_favorites_remove_all" => {
            let result: Result<i64> = (move || Ok(repos::favorites::remove_all(handle)? as i64))();
            Ok(RpcOutput::json(result?)?)
        }
        "db_histories_get_by_id" => {
            let id: i64 = args.take("id")?;
            let result: Result<Option<String>> =
                (move || Ok(repos::record_json(repos::histories::get_by_id(handle, id)?)))();
            Ok(RpcOutput::optional_text(result?))
        }
        "db_histories_get_by_key" => {
            let unique_key: String = args.take("uniqueKey")?;
            let result: Result<Option<String>> = (move || {
                Ok(repos::record_json(repos::histories::get_by_key(
                    handle,
                    &unique_key,
                )?))
            })();
            Ok(RpcOutput::optional_text(result?))
        }
        "db_histories_get_by_keys" => {
            let unique_keys: Vec<String> = args.take("uniqueKeys")?;
            let result: Result<String> = (move || {
                Ok(repos::records_json(repos::histories::get_by_keys(
                    handle,
                    &unique_keys,
                )?))
            })();
            Ok(RpcOutput::text(result?))
        }
        "db_histories_get_all" => {
            let result: Result<String> =
                (move || Ok(repos::records_json(repos::histories::get_all(handle)?)))();
            Ok(RpcOutput::text(result?))
        }
        "db_histories_list_keys_by_source" => {
            let source: String = args.take("source")?;
            let result: Result<Vec<String>> =
                (move || repos::histories::list_keys_by_source(handle, &source))();
            Ok(RpcOutput::json(result?)?)
        }
        "db_histories_list_active" => {
            let ascending: bool = args.take("ascending")?;
            let limit: Option<i64> = args.take("limit")?;
            let offset: Option<i64> = args.take("offset")?;
            let result: Result<String> = (move || {
                Ok(repos::records_json(repos::histories::list_active(
                    handle, ascending, limit, offset,
                )?))
            })();
            Ok(RpcOutput::text(result?))
        }
        "db_histories_count" => {
            let result: Result<i64> = (move || repos::histories::count(handle))();
            Ok(RpcOutput::json(result?)?)
        }
        "db_histories_put" => {
            let record_json: String = args.take("recordJson")?;
            let result: Result<i64> = (move || {
                let record = repos::parse_value(&record_json)?;
                repos::histories::put(handle, &record)
            })();
            Ok(RpcOutput::json(result?)?)
        }
        "db_histories_put_many" => {
            let records_json: String = args.take("recordsJson")?;
            let result: Result<Vec<i64>> = (move || {
                let records = repos::parse_records(&records_json)?;
                repos::histories::put_many(handle, &records)
            })();
            Ok(RpcOutput::json(result?)?)
        }
        "db_histories_mark_deleted_by_keys" => {
            let unique_keys: Vec<String> = args.take("uniqueKeys")?;
            let result: Result<i64> =
                (move || repos::histories::mark_deleted_by_keys(handle, &unique_keys))();
            Ok(RpcOutput::json(result?)?)
        }
        "db_histories_remove_by_id" => {
            let id: i64 = args.take("id")?;
            let result: Result<i64> =
                (move || Ok(repos::histories::remove_by_id(handle, id)? as i64))();
            Ok(RpcOutput::json(result?)?)
        }
        "db_histories_remove_all" => {
            let result: Result<i64> = (move || Ok(repos::histories::remove_all(handle)? as i64))();
            Ok(RpcOutput::json(result?)?)
        }
        "db_downloads_get_by_id" => {
            let id: i64 = args.take("id")?;
            let result: Result<Option<String>> =
                (move || Ok(repos::record_json(repos::downloads::get_by_id(handle, id)?)))();
            Ok(RpcOutput::optional_text(result?))
        }
        "db_downloads_get_by_key" => {
            let unique_key: String = args.take("uniqueKey")?;
            let result: Result<Option<String>> = (move || {
                Ok(repos::record_json(repos::downloads::get_by_key(
                    handle,
                    &unique_key,
                )?))
            })();
            Ok(RpcOutput::optional_text(result?))
        }
        "db_downloads_get_by_keys" => {
            let unique_keys: Vec<String> = args.take("uniqueKeys")?;
            let result: Result<String> = (move || {
                Ok(repos::records_json(repos::downloads::get_by_keys(
                    handle,
                    &unique_keys,
                )?))
            })();
            Ok(RpcOutput::text(result?))
        }
        "db_downloads_get_chapters_json" => {
            let unique_key: String = args.take("uniqueKey")?;
            let result: Result<Option<String>> =
                (move || repos::downloads::get_chapters_json(handle, &unique_key))();
            Ok(RpcOutput::optional_text(result?))
        }
        "db_downloads_get_detail_json" => {
            let unique_key: String = args.take("uniqueKey")?;
            let result: Result<Option<String>> =
                (move || repos::downloads::get_detail_json(handle, &unique_key))();
            Ok(RpcOutput::optional_text(result?))
        }
        "db_downloads_get_chapter_payload" => {
            let unique_key: String = args.take("uniqueKey")?;
            let result: Result<Option<String>> =
                (move || repos::downloads::get_chapter_payload(handle, &unique_key))();
            Ok(RpcOutput::optional_text(result?))
        }
        "db_downloads_get_shelf_by_keys" => {
            let unique_keys: Vec<String> = args.take("uniqueKeys")?;
            let result: Result<String> = (move || {
                Ok(repos::records_json(repos::downloads::get_shelf_by_keys(
                    handle,
                    &unique_keys,
                )?))
            })();
            Ok(RpcOutput::text(result?))
        }
        "db_downloads_get_first_by_comic_id" => {
            let comic_id: String = args.take("comicId")?;
            let result: Result<Option<String>> = (move || {
                Ok(repos::record_json(repos::downloads::get_first_by_comic_id(
                    handle, &comic_id,
                )?))
            })();
            Ok(RpcOutput::optional_text(result?))
        }
        "db_downloads_get_all" => {
            let result: Result<String> =
                (move || Ok(repos::records_json(repos::downloads::get_all(handle)?)))();
            Ok(RpcOutput::text(result?))
        }
        "db_downloads_list_keys_by_source" => {
            let source: String = args.take("source")?;
            let result: Result<Vec<String>> =
                (move || repos::downloads::list_keys_by_source(handle, &source))();
            Ok(RpcOutput::json(result?)?)
        }
        "db_downloads_list_active" => {
            let result: Result<String> =
                (move || Ok(repos::records_json(repos::downloads::list_active(handle)?)))();
            Ok(RpcOutput::text(result?))
        }
        "db_downloads_count" => {
            let result: Result<i64> = (move || repos::downloads::count(handle))();
            Ok(RpcOutput::json(result?)?)
        }
        "db_downloads_put" => {
            let record_json: String = args.take("recordJson")?;
            let result: Result<i64> = (move || {
                let record = repos::parse_value(&record_json)?;
                repos::downloads::put(handle, &record)
            })();
            Ok(RpcOutput::json(result?)?)
        }
        "db_downloads_put_many" => {
            let records_json: String = args.take("recordsJson")?;
            let result: Result<Vec<i64>> = (move || {
                let records = repos::parse_records(&records_json)?;
                repos::downloads::put_many(handle, &records)
            })();
            Ok(RpcOutput::json(result?)?)
        }
        "db_downloads_remove_by_id" => {
            let id: i64 = args.take("id")?;
            let result: Result<i64> =
                (move || Ok(repos::downloads::remove_by_id(handle, id)? as i64))();
            Ok(RpcOutput::json(result?)?)
        }
        "db_downloads_remove_all" => {
            let result: Result<i64> = (move || Ok(repos::downloads::remove_all(handle)? as i64))();
            Ok(RpcOutput::json(result?)?)
        }
        "db_folders_get_by_id" => {
            let id: i64 = args.take("id")?;
            let result: Result<Option<String>> =
                (move || Ok(repos::record_json(repos::folders::get_by_id(handle, id)?)))();
            Ok(RpcOutput::optional_text(result?))
        }
        "db_folders_get_by_unique_key" => {
            let unique_key: String = args.take("uniqueKey")?;
            let result: Result<Option<String>> = (move || {
                Ok(repos::record_json(repos::folders::get_by_unique_key(
                    handle,
                    &unique_key,
                )?))
            })();
            Ok(RpcOutput::optional_text(result?))
        }
        "db_folders_get_by_sync_id" => {
            let sync_id: String = args.take("syncId")?;
            let result: Result<Option<String>> = (move || {
                Ok(repos::record_json(repos::folders::get_by_sync_id(
                    handle, &sync_id,
                )?))
            })();
            Ok(RpcOutput::optional_text(result?))
        }
        "db_folders_get_all" => {
            let result: Result<String> =
                (move || Ok(repos::records_json(repos::folders::get_all(handle)?)))();
            Ok(RpcOutput::text(result?))
        }
        "db_folders_list_by_type" => {
            let type_data: String = args.take("typeData")?;
            let ascending: bool = args.take("ascending")?;
            let result: Result<String> = (move || {
                Ok(repos::records_json(repos::folders::list_by_type(
                    handle, &type_data, ascending,
                )?))
            })();
            Ok(RpcOutput::text(result?))
        }
        "db_folders_list_children" => {
            let parent_sync_id: Option<String> = args.take("parentSyncId")?;
            let type_data: String = args.take("typeData")?;
            let ascending: bool = args.take("ascending")?;
            let result: Result<String> = (move || {
                Ok(repos::records_json(repos::folders::list_children(
                    handle,
                    parent_sync_id.as_deref(),
                    &type_data,
                    ascending,
                )?))
            })();
            Ok(RpcOutput::text(result?))
        }
        "db_folders_list_active_by_type" => {
            let type_data: String = args.take("typeData")?;
            let ascending: bool = args.take("ascending")?;
            let result: Result<String> = (move || {
                Ok(repos::records_json(repos::folders::list_active_by_type(
                    handle, &type_data, ascending,
                )?))
            })();
            Ok(RpcOutput::text(result?))
        }
        "db_folders_list_active_children" => {
            let parent_sync_id: Option<String> = args.take("parentSyncId")?;
            let type_data: String = args.take("typeData")?;
            let ascending: bool = args.take("ascending")?;
            let result: Result<String> = (move || {
                Ok(repos::records_json(repos::folders::list_active_children(
                    handle,
                    parent_sync_id.as_deref(),
                    &type_data,
                    ascending,
                )?))
            })();
            Ok(RpcOutput::text(result?))
        }
        "db_folders_list_by_sync_ids" => {
            let sync_ids: Vec<String> = args.take("syncIds")?;
            let result: Result<String> = (move || {
                Ok(repos::records_json(repos::folders::list_by_sync_ids(
                    handle, &sync_ids,
                )?))
            })();
            Ok(RpcOutput::text(result?))
        }
        "db_folders_count" => {
            let result: Result<i64> = (move || repos::folders::count(handle))();
            Ok(RpcOutput::json(result?)?)
        }
        "db_folders_put" => {
            let record_json: String = args.take("recordJson")?;
            let result: Result<i64> = (move || {
                let record = repos::parse_value(&record_json)?;
                repos::folders::put(handle, &record)
            })();
            Ok(RpcOutput::json(result?)?)
        }
        "db_folders_put_many" => {
            let records_json: String = args.take("recordsJson")?;
            let result: Result<Vec<i64>> = (move || {
                let records = repos::parse_records(&records_json)?;
                repos::folders::put_many(handle, &records)
            })();
            Ok(RpcOutput::json(result?)?)
        }
        "db_folders_remove_by_id" => {
            let id: i64 = args.take("id")?;
            let result: Result<i64> =
                (move || Ok(repos::folders::remove_by_id(handle, id)? as i64))();
            Ok(RpcOutput::json(result?)?)
        }
        "db_folders_remove_by_type" => {
            let type_data: String = args.take("typeData")?;
            let result: Result<i64> =
                (move || Ok(repos::folders::remove_by_type(handle, &type_data)? as i64))();
            Ok(RpcOutput::json(result?)?)
        }
        "db_folders_remove_all" => {
            let result: Result<i64> = (move || Ok(repos::folders::remove_all(handle)? as i64))();
            Ok(RpcOutput::json(result?)?)
        }
        "db_links_get_by_id" => {
            let id: i64 = args.take("id")?;
            let result: Result<Option<String>> =
                (move || Ok(repos::record_json(repos::links::get_by_id(handle, id)?)))();
            Ok(RpcOutput::optional_text(result?))
        }
        "db_links_get_by_unique_key" => {
            let unique_key: String = args.take("uniqueKey")?;
            let result: Result<Option<String>> = (move || {
                Ok(repos::record_json(repos::links::get_by_unique_key(
                    handle,
                    &unique_key,
                )?))
            })();
            Ok(RpcOutput::optional_text(result?))
        }
        "db_links_get_all" => {
            let result: Result<String> =
                (move || Ok(repos::records_json(repos::links::get_all(handle)?)))();
            Ok(RpcOutput::text(result?))
        }
        "db_links_list_by_type" => {
            let type_data: String = args.take("typeData")?;
            let ascending: bool = args.take("ascending")?;
            let result: Result<String> = (move || {
                Ok(repos::records_json(repos::links::list_by_type(
                    handle, &type_data, ascending,
                )?))
            })();
            Ok(RpcOutput::text(result?))
        }
        "db_links_list_by_folder" => {
            let folder_sync_id: Option<String> = args.take("folderSyncId")?;
            let type_data: String = args.take("typeData")?;
            let ascending: bool = args.take("ascending")?;
            let result: Result<String> = (move || {
                Ok(repos::records_json(repos::links::list_by_folder(
                    handle,
                    folder_sync_id.as_deref(),
                    &type_data,
                    ascending,
                )?))
            })();
            Ok(RpcOutput::text(result?))
        }
        "db_links_list_active_by_type" => {
            let type_data: String = args.take("typeData")?;
            let ascending: bool = args.take("ascending")?;
            let result: Result<String> = (move || {
                Ok(repos::records_json(repos::links::list_active_by_type(
                    handle, &type_data, ascending,
                )?))
            })();
            Ok(RpcOutput::text(result?))
        }
        "db_links_list_active_by_folder" => {
            let folder_sync_id: Option<String> = args.take("folderSyncId")?;
            let type_data: String = args.take("typeData")?;
            let ascending: bool = args.take("ascending")?;
            let result: Result<String> = (move || {
                Ok(repos::records_json(repos::links::list_active_by_folder(
                    handle,
                    folder_sync_id.as_deref(),
                    &type_data,
                    ascending,
                )?))
            })();
            Ok(RpcOutput::text(result?))
        }
        "db_links_list_shelf_links" => {
            let type_data: String = args.take("typeData")?;
            let folder_sync_id: Option<String> = args.take("folderSyncId")?;
            let all_folders: bool = args.take("allFolders")?;
            let sort: String = args.take("sort")?;
            let offset: i64 = args.take("offset")?;
            let limit: i64 = args.take("limit")?;
            let result: Result<String> = (move || {
                Ok(repos::records_json(repos::links::list_shelf_links(
                    handle,
                    &type_data,
                    folder_sync_id.as_deref(),
                    all_folders,
                    &sort,
                    offset,
                    limit,
                )?))
            })();
            Ok(RpcOutput::text(result?))
        }
        "db_links_count_active_by_folder" => {
            let type_data: String = args.take("typeData")?;
            let sources: Vec<String> = args.take("sources")?;
            let result: Result<String> = (move || {
                let counts = repos::links::count_active_by_folder(handle, &type_data, &sources)?;
                Ok(repos::object_json(counts))
            })();
            Ok(RpcOutput::text(result?))
        }
        "db_links_latest_comic_key_by_folder" => {
            let type_data: String = args.take("typeData")?;
            let sources: Vec<String> = args.take("sources")?;
            let result: Result<String> = (move || {
                let latest =
                    repos::links::latest_comic_key_by_folder(handle, &type_data, &sources)?;
                Ok(repos::object_json(latest))
            })();
            Ok(RpcOutput::text(result?))
        }
        "db_links_list_active_by_comic" => {
            let comic_unique_key: String = args.take("comicUniqueKey")?;
            let type_data: String = args.take("typeData")?;
            let result: Result<String> = (move || {
                Ok(repos::records_json(repos::links::list_active_by_comic(
                    handle,
                    &comic_unique_key,
                    &type_data,
                )?))
            })();
            Ok(RpcOutput::text(result?))
        }
        "db_links_list_by_comic" => {
            let comic_unique_key: String = args.take("comicUniqueKey")?;
            let type_data: Option<String> = args.take("typeData")?;
            let result: Result<String> = (move || {
                Ok(repos::records_json(repos::links::list_by_comic(
                    handle,
                    &comic_unique_key,
                    type_data.as_deref(),
                )?))
            })();
            Ok(RpcOutput::text(result?))
        }
        "db_links_list_by_folder_sync_ids" => {
            let sync_ids: Vec<String> = args.take("syncIds")?;
            let type_data: Option<String> = args.take("typeData")?;
            let result: Result<String> = (move || {
                Ok(repos::records_json(repos::links::list_by_folder_sync_ids(
                    handle,
                    &sync_ids,
                    type_data.as_deref(),
                )?))
            })();
            Ok(RpcOutput::text(result?))
        }
        "db_links_count" => {
            let result: Result<i64> = (move || repos::links::count(handle))();
            Ok(RpcOutput::json(result?)?)
        }
        "db_links_put" => {
            let record_json: String = args.take("recordJson")?;
            let result: Result<i64> = (move || {
                let record = repos::parse_value(&record_json)?;
                repos::links::put(handle, &record)
            })();
            Ok(RpcOutput::json(result?)?)
        }
        "db_links_put_many" => {
            let records_json: String = args.take("recordsJson")?;
            let result: Result<Vec<i64>> = (move || {
                let records = repos::parse_records(&records_json)?;
                repos::links::put_many(handle, &records)
            })();
            Ok(RpcOutput::json(result?)?)
        }
        "db_links_remove_by_id" => {
            let id: i64 = args.take("id")?;
            let result: Result<i64> =
                (move || Ok(repos::links::remove_by_id(handle, id)? as i64))();
            Ok(RpcOutput::json(result?)?)
        }
        "db_links_remove_by_type" => {
            let type_data: String = args.take("typeData")?;
            let result: Result<i64> =
                (move || Ok(repos::links::remove_by_type(handle, &type_data)? as i64))();
            Ok(RpcOutput::json(result?)?)
        }
        "db_links_remove_all" => {
            let result: Result<i64> = (move || Ok(repos::links::remove_all(handle)? as i64))();
            Ok(RpcOutput::json(result?)?)
        }
        "db_follows_get_by_id" => {
            let id: i64 = args.take("id")?;
            let result: Result<Option<String>> =
                (move || Ok(repos::record_json(repos::follows::get_by_id(handle, id)?)))();
            Ok(RpcOutput::optional_text(result?))
        }
        "db_follows_get_by_key" => {
            let unique_key: String = args.take("uniqueKey")?;
            let result: Result<Option<String>> = (move || {
                Ok(repos::record_json(repos::follows::get_by_key(
                    handle,
                    &unique_key,
                )?))
            })();
            Ok(RpcOutput::optional_text(result?))
        }
        "db_follows_get_all" => {
            let result: Result<String> =
                (move || Ok(repos::records_json(repos::follows::get_all(handle)?)))();
            Ok(RpcOutput::text(result?))
        }
        "db_follows_list_active" => {
            let result: Result<String> =
                (move || Ok(repos::records_json(repos::follows::list_active(handle)?)))();
            Ok(RpcOutput::text(result?))
        }
        "db_follows_count" => {
            let result: Result<i64> = (move || repos::follows::count(handle))();
            Ok(RpcOutput::json(result?)?)
        }
        "db_follows_put" => {
            let record_json: String = args.take("recordJson")?;
            let result: Result<i64> = (move || {
                let record = repos::parse_value(&record_json)?;
                repos::follows::put(handle, &record)
            })();
            Ok(RpcOutput::json(result?)?)
        }
        "db_follows_put_many" => {
            let records_json: String = args.take("recordsJson")?;
            let result: Result<Vec<i64>> = (move || {
                let records = repos::parse_records(&records_json)?;
                repos::follows::put_many(handle, &records)
            })();
            Ok(RpcOutput::json(result?)?)
        }
        "db_follows_remove_all" => {
            let result: Result<i64> = (move || Ok(repos::follows::remove_all(handle)? as i64))();
            Ok(RpcOutput::json(result?)?)
        }
        "db_search_subscriptions_get_by_id" => {
            let id: i64 = args.take("id")?;
            let result: Result<Option<String>> = (move || {
                Ok(repos::record_json(repos::search_subscriptions::get_by_id(
                    handle, id,
                )?))
            })();
            Ok(RpcOutput::optional_text(result?))
        }
        "db_search_subscriptions_get_by_key" => {
            let unique_key: String = args.take("uniqueKey")?;
            let result: Result<Option<String>> = (move || {
                Ok(repos::record_json(repos::search_subscriptions::get_by_key(
                    handle,
                    &unique_key,
                )?))
            })();
            Ok(RpcOutput::optional_text(result?))
        }
        "db_search_subscriptions_get_all" => {
            let result: Result<String> = (move || {
                Ok(repos::records_json(repos::search_subscriptions::get_all(
                    handle,
                )?))
            })();
            Ok(RpcOutput::text(result?))
        }
        "db_search_subscriptions_list_active" => {
            let result: Result<String> = (move || {
                Ok(repos::records_json(
                    repos::search_subscriptions::list_active(handle)?,
                ))
            })();
            Ok(RpcOutput::text(result?))
        }
        "db_search_subscriptions_count" => {
            let result: Result<i64> = (move || repos::search_subscriptions::count(handle))();
            Ok(RpcOutput::json(result?)?)
        }
        "db_search_subscriptions_put" => {
            let record_json: String = args.take("recordJson")?;
            let result: Result<i64> = (move || {
                let record = repos::parse_value(&record_json)?;
                repos::search_subscriptions::put(handle, &record)
            })();
            Ok(RpcOutput::json(result?)?)
        }
        "db_search_subscriptions_put_many" => {
            let records_json: String = args.take("recordsJson")?;
            let result: Result<Vec<i64>> = (move || {
                let records = repos::parse_records(&records_json)?;
                repos::search_subscriptions::put_many(handle, &records)
            })();
            Ok(RpcOutput::json(result?)?)
        }
        "db_search_subscriptions_remove_all" => {
            let result: Result<i64> =
                (move || Ok(repos::search_subscriptions::remove_all(handle)? as i64))();
            Ok(RpcOutput::json(result?)?)
        }
        "db_read_preferences_get_by_key" => {
            let unique_key: String = args.take("uniqueKey")?;
            let result: Result<Option<String>> = (move || {
                Ok(repos::record_json(repos::reader::preference_get_by_key(
                    handle,
                    &unique_key,
                )?))
            })();
            Ok(RpcOutput::optional_text(result?))
        }
        "db_read_preferences_get_all" => {
            let result: Result<String> = (move || {
                Ok(repos::records_json(repos::reader::preference_get_all(
                    handle,
                )?))
            })();
            Ok(RpcOutput::text(result?))
        }
        "db_read_preferences_list_active" => {
            let result: Result<String> = (move || {
                Ok(repos::records_json(repos::reader::preference_list_active(
                    handle,
                )?))
            })();
            Ok(RpcOutput::text(result?))
        }
        "db_read_preferences_count" => {
            let result: Result<i64> = (move || repos::reader::preference_count(handle))();
            Ok(RpcOutput::json(result?)?)
        }
        "db_read_preferences_put" => {
            let record_json: String = args.take("recordJson")?;
            let result: Result<i64> = (move || {
                let record = repos::parse_value(&record_json)?;
                repos::reader::preference_put(handle, &record)
            })();
            Ok(RpcOutput::json(result?)?)
        }
        "db_read_preferences_put_many" => {
            let records_json: String = args.take("recordsJson")?;
            let result: Result<Vec<i64>> = (move || {
                let records = repos::parse_records(&records_json)?;
                repos::reader::preference_put_many(handle, &records)
            })();
            Ok(RpcOutput::json(result?)?)
        }
        "db_read_preferences_remove_all" => {
            let result: Result<i64> =
                (move || Ok(repos::reader::preference_remove_all(handle)? as i64))();
            Ok(RpcOutput::json(result?)?)
        }
        "db_read_chapters_get_by_key" => {
            let unique_key: String = args.take("uniqueKey")?;
            let result: Result<Option<String>> = (move || {
                Ok(repos::record_json(repos::reader::chapter_get_by_key(
                    handle,
                    &unique_key,
                )?))
            })();
            Ok(RpcOutput::optional_text(result?))
        }
        "db_read_chapters_list_by_comic" => {
            let source: String = args.take("source")?;
            let comic_id: String = args.take("comicId")?;
            let result: Result<String> = (move || {
                Ok(repos::records_json(repos::reader::chapter_list_by_comic(
                    handle, &source, &comic_id,
                )?))
            })();
            Ok(RpcOutput::text(result?))
        }
        "db_read_chapters_get_all" => {
            let result: Result<String> =
                (move || Ok(repos::records_json(repos::reader::chapter_get_all(handle)?)))();
            Ok(RpcOutput::text(result?))
        }
        "db_read_chapters_count" => {
            let result: Result<i64> = (move || repos::reader::chapter_count(handle))();
            Ok(RpcOutput::json(result?)?)
        }
        "db_read_chapters_put" => {
            let record_json: String = args.take("recordJson")?;
            let result: Result<i64> = (move || {
                let record = repos::parse_value(&record_json)?;
                repos::reader::chapter_put(handle, &record)
            })();
            Ok(RpcOutput::json(result?)?)
        }
        "db_read_chapters_put_many" => {
            let records_json: String = args.take("recordsJson")?;
            let result: Result<Vec<i64>> = (move || {
                let records = repos::parse_records(&records_json)?;
                repos::reader::chapter_put_many(handle, &records)
            })();
            Ok(RpcOutput::json(result?)?)
        }
        "db_read_chapters_remove_all" => {
            let result: Result<i64> =
                (move || Ok(repos::reader::chapter_remove_all(handle)? as i64))();
            Ok(RpcOutput::json(result?)?)
        }
        "db_bookmarks_get_by_id" => {
            let id: i64 = args.take("id")?;
            let result: Result<Option<String>> =
                (move || Ok(repos::record_json(repos::bookmarks::get_by_id(handle, id)?)))();
            Ok(RpcOutput::optional_text(result?))
        }
        "db_bookmarks_get_by_key" => {
            let unique_key: String = args.take("uniqueKey")?;
            let result: Result<Option<String>> = (move || {
                Ok(repos::record_json(repos::bookmarks::get_by_key(
                    handle,
                    &unique_key,
                )?))
            })();
            Ok(RpcOutput::optional_text(result?))
        }
        "db_bookmarks_get_all" => {
            let result: Result<String> =
                (move || Ok(repos::records_json(repos::bookmarks::get_all(handle)?)))();
            Ok(RpcOutput::text(result?))
        }
        "db_bookmarks_count" => {
            let result: Result<i64> = (move || repos::bookmarks::count(handle))();
            Ok(RpcOutput::json(result?)?)
        }
        "db_bookmarks_put" => {
            let record_json: String = args.take("recordJson")?;
            let result: Result<i64> = (move || {
                let record = repos::parse_value(&record_json)?;
                repos::bookmarks::put(handle, &record)
            })();
            Ok(RpcOutput::json(result?)?)
        }
        "db_bookmarks_remove_by_id" => {
            let id: i64 = args.take("id")?;
            let result: Result<i64> =
                (move || Ok(repos::bookmarks::remove_by_id(handle, id)? as i64))();
            Ok(RpcOutput::json(result?)?)
        }
        "db_bookmarks_remove_all" => {
            let result: Result<i64> = (move || Ok(repos::bookmarks::remove_all(handle)? as i64))();
            Ok(RpcOutput::json(result?)?)
        }
        "db_download_tasks_get_by_id" => {
            let id: i64 = args.take("id")?;
            let result: Result<Option<String>> = (move || {
                Ok(repos::record_json(repos::download_tasks::get_by_id(
                    handle, id,
                )?))
            })();
            Ok(RpcOutput::optional_text(result?))
        }
        "db_download_tasks_get_all" => {
            let result: Result<String> =
                (move || Ok(repos::records_json(repos::download_tasks::get_all(handle)?)))();
            Ok(RpcOutput::text(result?))
        }
        "db_download_tasks_list_incomplete" => {
            let result: Result<String> = (move || {
                Ok(repos::records_json(repos::download_tasks::list_incomplete(
                    handle,
                )?))
            })();
            Ok(RpcOutput::text(result?))
        }
        "db_download_tasks_list_completed" => {
            let result: Result<String> = (move || {
                Ok(repos::records_json(repos::download_tasks::list_completed(
                    handle,
                )?))
            })();
            Ok(RpcOutput::text(result?))
        }
        "db_download_tasks_list_by_comic_id" => {
            let comic_id: String = args.take("comicId")?;
            let result: Result<String> = (move || {
                Ok(repos::records_json(
                    repos::download_tasks::list_by_comic_id(handle, &comic_id)?,
                ))
            })();
            Ok(RpcOutput::text(result?))
        }
        "db_download_tasks_count" => {
            let result: Result<i64> = (move || repos::download_tasks::count(handle))();
            Ok(RpcOutput::json(result?)?)
        }
        "db_download_tasks_count_incomplete" => {
            let result: Result<i64> = (move || repos::download_tasks::count_incomplete(handle))();
            Ok(RpcOutput::json(result?)?)
        }
        "db_download_tasks_put" => {
            let record_json: String = args.take("recordJson")?;
            let result: Result<i64> = (move || {
                let record = repos::parse_value(&record_json)?;
                repos::download_tasks::put(handle, &record)
            })();
            Ok(RpcOutput::json(result?)?)
        }
        "db_download_tasks_put_many" => {
            let records_json: String = args.take("recordsJson")?;
            let result: Result<Vec<i64>> = (move || {
                let records = repos::parse_records(&records_json)?;
                repos::download_tasks::put_many(handle, &records)
            })();
            Ok(RpcOutput::json(result?)?)
        }
        "db_download_tasks_remove_by_id" => {
            let id: i64 = args.take("id")?;
            let result: Result<i64> =
                (move || Ok(repos::download_tasks::remove_by_id(handle, id)? as i64))();
            Ok(RpcOutput::json(result?)?)
        }
        "db_download_tasks_remove_by_ids" => {
            let ids: Vec<i64> = args.take("ids")?;
            let result: Result<i64> =
                (move || Ok(repos::download_tasks::remove_by_ids(handle, &ids)? as i64))();
            Ok(RpcOutput::json(result?)?)
        }
        "db_download_tasks_remove_all" => {
            let result: Result<i64> =
                (move || Ok(repos::download_tasks::remove_all(handle)? as i64))();
            Ok(RpcOutput::json(result?)?)
        }
        "db_download_tasks_save_download_record_with_root_link" => {
            let record_json: String = args.take("recordJson")?;
            let link_unique_key: String = args.take("linkUniqueKey")?;
            let link_comic_key: String = args.take("linkComicKey")?;
            let device_id: String = args.take("deviceId")?;
            let result: Result<i64> = (move || {
                let record = repos::parse_value(&record_json)?;
                repos::download_tasks::save_download_record_with_root_link(
                    handle,
                    &record,
                    &link_unique_key,
                    &link_comic_key,
                    &device_id,
                )
            })();
            Ok(RpcOutput::json(result?)?)
        }
        "db_plugins_list_infos" => {
            let result: Result<String> =
                (move || Ok(repos::records_json(repos::plugins::list_infos(handle)?)))();
            Ok(RpcOutput::text(result?))
        }
        "db_plugins_list_infos_with_scripts" => {
            let result: Result<String> = (move || {
                Ok(repos::records_json(
                    repos::plugins::list_infos_with_scripts(handle)?,
                ))
            })();
            Ok(RpcOutput::text(result?))
        }
        "db_plugins_get_info_by_id" => {
            let id: i64 = args.take("id")?;
            let result: Result<Option<String>> = (move || {
                Ok(repos::record_json(repos::plugins::get_info_by_id(
                    handle, id,
                )?))
            })();
            Ok(RpcOutput::optional_text(result?))
        }
        "db_plugins_get_info_by_uuid" => {
            let uuid: String = args.take("uuid")?;
            let result: Result<Option<String>> = (move || {
                Ok(repos::record_json(repos::plugins::get_info_by_uuid(
                    handle, &uuid,
                )?))
            })();
            Ok(RpcOutput::optional_text(result?))
        }
        "db_plugins_get_info_with_script_by_uuid" => {
            let uuid: String = args.take("uuid")?;
            let result: Result<Option<String>> = (move || {
                Ok(repos::record_json(
                    repos::plugins::get_info_with_script_by_uuid(handle, &uuid)?,
                ))
            })();
            Ok(RpcOutput::optional_text(result?))
        }
        "db_plugins_get_script_by_uuid" => {
            let uuid: String = args.take("uuid")?;
            let result: Result<String> =
                (move || repos::plugins::get_script_by_uuid(handle, &uuid))();
            Ok(RpcOutput::text(result?))
        }
        "db_plugins_get_script_revision_by_uuid" => {
            let uuid: String = args.take("uuid")?;
            let result: Result<String> =
                (move || repos::plugins::get_script_revision_by_uuid(handle, &uuid))();
            Ok(RpcOutput::text(result?))
        }
        "db_plugins_list_deleted_infos" => {
            let result: Result<String> = (move || {
                Ok(repos::records_json(repos::plugins::list_deleted_infos(
                    handle,
                )?))
            })();
            Ok(RpcOutput::text(result?))
        }
        "db_plugins_put_info" => {
            let record_json: String = args.take("recordJson")?;
            let result: Result<i64> = (move || {
                let record = repos::parse_value(&record_json)?;
                repos::plugins::put_info(handle, &record)
            })();
            Ok(RpcOutput::json(result?)?)
        }
        "db_plugins_put_info_with_script" => {
            let record_json: String = args.take("recordJson")?;
            let result: Result<i64> = (move || {
                let record = repos::parse_value(&record_json)?;
                repos::plugins::put_info_with_script(handle, &record)
            })();
            Ok(RpcOutput::json(result?)?)
        }
        "db_plugins_put_infos" => {
            let records_json: String = args.take("recordsJson")?;
            let result: Result<Vec<i64>> = (move || {
                let records = repos::parse_records(&records_json)?;
                repos::plugins::put_infos(handle, &records)
            })();
            Ok(RpcOutput::json(result?)?)
        }
        "db_plugins_put_infos_with_scripts" => {
            let records_json: String = args.take("recordsJson")?;
            let result: Result<Vec<i64>> = (move || {
                let records = repos::parse_records(&records_json)?;
                repos::plugins::put_infos_with_scripts(handle, &records)
            })();
            Ok(RpcOutput::json(result?)?)
        }
        "db_plugins_put_script" => {
            let uuid: String = args.take("uuid")?;
            let origin_script: String = args.take("originScript")?;
            let result: Result<i64> =
                (move || Ok(repos::plugins::put_script(handle, &uuid, &origin_script)? as i64))();
            Ok(RpcOutput::json(result?)?)
        }
        "db_plugins_remove_script_by_uuid" => {
            let uuid: String = args.take("uuid")?;
            let result: Result<i64> =
                (move || Ok(repos::plugins::remove_script_by_uuid(handle, &uuid)? as i64))();
            Ok(RpcOutput::json(result?)?)
        }
        "db_plugins_remove_info_by_id" => {
            let id: i64 = args.take("id")?;
            let result: Result<i64> =
                (move || Ok(repos::plugins::remove_info_by_id(handle, id)? as i64))();
            Ok(RpcOutput::json(result?)?)
        }
        "db_plugins_remove_infos_by_ids" => {
            let ids: Vec<i64> = args.take("ids")?;
            let result: Result<i64> =
                (move || Ok(repos::plugins::remove_infos_by_ids(handle, &ids)? as i64))();
            Ok(RpcOutput::json(result?)?)
        }
        "db_plugins_remove_all_infos" => {
            let result: Result<i64> =
                (move || Ok(repos::plugins::remove_all_infos(handle)? as i64))();
            Ok(RpcOutput::json(result?)?)
        }
        "db_plugins_list_configs" => {
            let result: Result<String> =
                (move || Ok(repos::records_json(repos::plugins::list_configs(handle)?)))();
            Ok(RpcOutput::text(result?))
        }
        "db_plugins_get_config_by_id" => {
            let id: i64 = args.take("id")?;
            let result: Result<Option<String>> = (move || {
                Ok(repos::record_json(repos::plugins::get_config_by_id(
                    handle, id,
                )?))
            })();
            Ok(RpcOutput::optional_text(result?))
        }
        "db_plugins_get_config_by_name" => {
            let name: String = args.take("name")?;
            let result: Result<Option<String>> = (move || {
                Ok(repos::record_json(repos::plugins::get_config_by_name(
                    handle, &name,
                )?))
            })();
            Ok(RpcOutput::optional_text(result?))
        }
        "db_plugins_put_config" => {
            let record_json: String = args.take("recordJson")?;
            let result: Result<i64> = (move || {
                let record = repos::parse_value(&record_json)?;
                repos::plugins::put_config(handle, &record)
            })();
            Ok(RpcOutput::json(result?)?)
        }
        "db_plugins_put_configs" => {
            let records_json: String = args.take("recordsJson")?;
            let result: Result<Vec<i64>> = (move || {
                let records = repos::parse_records(&records_json)?;
                repos::plugins::put_configs(handle, &records)
            })();
            Ok(RpcOutput::json(result?)?)
        }
        "db_plugins_remove_config_by_ids" => {
            let ids: Vec<i64> = args.take("ids")?;
            let result: Result<i64> =
                (move || Ok(repos::plugins::remove_config_by_ids(handle, &ids)? as i64))();
            Ok(RpcOutput::json(result?)?)
        }
        "db_plugins_remove_config_by_name" => {
            let name: String = args.take("name")?;
            let result: Result<i64> =
                (move || Ok(repos::plugins::remove_config_by_name(handle, &name)? as i64))();
            Ok(RpcOutput::json(result?)?)
        }
        "db_plugins_remove_all_configs" => {
            let result: Result<i64> =
                (move || Ok(repos::plugins::remove_all_configs(handle)? as i64))();
            Ok(RpcOutput::json(result?)?)
        }
        "db_user_settings_get" => {
            let result: Result<Option<String>> =
                (move || Ok(repos::record_json(repos::user_settings::get(handle)?)))();
            Ok(RpcOutput::optional_text(result?))
        }
        "db_user_settings_put" => {
            let record_json: String = args.take("recordJson")?;
            let result: Result<()> = (move || {
                let record = repos::parse_value(&record_json)?;
                repos::user_settings::put(handle, &record)
            })();
            Ok({
                result?;
                RpcOutput::Empty
            })
        }
        "db_user_settings_get_global_data" => {
            let result: Result<Option<String>> =
                (move || repos::user_settings::get_global_setting_data(handle))();
            Ok(RpcOutput::optional_text(result?))
        }
        "db_user_settings_put_global_data" => {
            let data: String = args.take("data")?;
            let result: Result<()> =
                (move || repos::user_settings::put_global_setting_data(handle, &data))();
            Ok({
                result?;
                RpcOutput::Empty
            })
        }
        "db_legacy_list_bika_histories" => {
            let result: Result<String> = (move || {
                Ok(repos::records_json(repos::legacy::list_bika_histories(
                    handle,
                )?))
            })();
            Ok(RpcOutput::text(result?))
        }
        "db_legacy_list_bika_downloads" => {
            let result: Result<String> = (move || {
                Ok(repos::records_json(repos::legacy::list_bika_downloads(
                    handle,
                )?))
            })();
            Ok(RpcOutput::text(result?))
        }
        "db_legacy_list_jm_favorites" => {
            let result: Result<String> = (move || {
                Ok(repos::records_json(repos::legacy::list_jm_favorites(
                    handle,
                )?))
            })();
            Ok(RpcOutput::text(result?))
        }
        "db_legacy_list_jm_histories" => {
            let result: Result<String> = (move || {
                Ok(repos::records_json(repos::legacy::list_jm_histories(
                    handle,
                )?))
            })();
            Ok(RpcOutput::text(result?))
        }
        "db_legacy_list_jm_downloads" => {
            let result: Result<String> = (move || {
                Ok(repos::records_json(repos::legacy::list_jm_downloads(
                    handle,
                )?))
            })();
            Ok(RpcOutput::text(result?))
        }
        "db_legacy_clear_bika_histories" => {
            let result: Result<i64> =
                (move || Ok(repos::legacy::clear_bika_histories(handle)? as i64))();
            Ok(RpcOutput::json(result?)?)
        }
        "db_legacy_clear_bika_downloads" => {
            let result: Result<i64> =
                (move || Ok(repos::legacy::clear_bika_downloads(handle)? as i64))();
            Ok(RpcOutput::json(result?)?)
        }
        "db_legacy_clear_jm_favorites" => {
            let result: Result<i64> =
                (move || Ok(repos::legacy::clear_jm_favorites(handle)? as i64))();
            Ok(RpcOutput::json(result?)?)
        }
        "db_legacy_clear_jm_histories" => {
            let result: Result<i64> =
                (move || Ok(repos::legacy::clear_jm_histories(handle)? as i64))();
            Ok(RpcOutput::json(result?)?)
        }
        "db_legacy_clear_jm_downloads" => {
            let result: Result<i64> =
                (move || Ok(repos::legacy::clear_jm_downloads(handle)? as i64))();
            Ok(RpcOutput::json(result?)?)
        }
        "db_legacy_restore_bika_histories" => {
            let records_json: String = args.take("recordsJson")?;
            let result: Result<i64> = (move || {
                let records = repos::parse_records(&records_json)?;
                Ok(repos::legacy::restore_bika_histories(handle, &records)? as i64)
            })();
            Ok(RpcOutput::json(result?)?)
        }
        "db_legacy_restore_bika_downloads" => {
            let records_json: String = args.take("recordsJson")?;
            let result: Result<i64> = (move || {
                let records = repos::parse_records(&records_json)?;
                Ok(repos::legacy::restore_bika_downloads(handle, &records)? as i64)
            })();
            Ok(RpcOutput::json(result?)?)
        }
        "db_legacy_restore_jm_favorites" => {
            let records_json: String = args.take("recordsJson")?;
            let result: Result<i64> = (move || {
                let records = repos::parse_records(&records_json)?;
                Ok(repos::legacy::restore_jm_favorites(handle, &records)? as i64)
            })();
            Ok(RpcOutput::json(result?)?)
        }
        "db_legacy_restore_jm_histories" => {
            let records_json: String = args.take("recordsJson")?;
            let result: Result<i64> = (move || {
                let records = repos::parse_records(&records_json)?;
                Ok(repos::legacy::restore_jm_histories(handle, &records)? as i64)
            })();
            Ok(RpcOutput::json(result?)?)
        }
        "db_legacy_restore_jm_downloads" => {
            let records_json: String = args.take("recordsJson")?;
            let result: Result<i64> = (move || {
                let records = repos::parse_records(&records_json)?;
                Ok(repos::legacy::restore_jm_downloads(handle, &records)? as i64)
            })();
            Ok(RpcOutput::json(result?)?)
        }
        "db_replace_synced_comic_data" => {
            let payload_json: String = args.take("payloadJson")?;
            let result: Result<()> = (move || {
                let payload = repos::parse_value(&payload_json)?;
                repos::sync_backup::replace_synced_comic_data(handle, &payload)
            })();
            Ok({
                result?;
                RpcOutput::Empty
            })
        }
        "db_collect_all_data_json" => {
            let remove_ids: bool = args.take("removeIds")?;
            let include_download_folders: bool = args.take("includeDownloadFolders")?;
            let user_setting_json: Option<String> = args.take("userSettingJson")?;
            let result: Result<String> = (move || {
                repos::sync_backup::collect_all_data_json(
                    handle,
                    remove_ids,
                    include_download_folders,
                    user_setting_json.as_deref(),
                )
            })();
            Ok(RpcOutput::text(result?))
        }
        "db_restore_backup_data" => {
            let data_json: Option<String> = args.take("dataJson")?;
            let include_downloads: bool = args.take("includeDownloads")?;
            let device_id: String = args.take("deviceId")?;
            let result: Result<Option<String>> = (move || {
                repos::sync_backup::restore_backup_data(
                    handle,
                    data_json.as_deref(),
                    include_downloads,
                    &device_id,
                )
            })();
            Ok(RpcOutput::optional_text(result?))
        }
        _ => bail!("unknown database function: {name}"),
    }
}

/// 允许远端调用的仓库函数（不含事务控制）。
pub(super) const FUNCTIONS: &[&str] = &[
    "db_plugin_config_save",
    "db_plugin_config_load",
    "db_favorites_get_by_id",
    "db_favorites_get_by_key",
    "db_favorites_get_by_keys",
    "db_favorites_get_all",
    "db_favorites_list_keys_by_source",
    "db_favorites_list_active",
    "db_favorites_list_active_keys",
    "db_favorites_count",
    "db_favorites_put",
    "db_favorites_put_many",
    "db_favorites_mark_deleted_by_keys",
    "db_favorites_remove_by_id",
    "db_favorites_remove_all",
    "db_histories_get_by_id",
    "db_histories_get_by_key",
    "db_histories_get_by_keys",
    "db_histories_get_all",
    "db_histories_list_keys_by_source",
    "db_histories_list_active",
    "db_histories_count",
    "db_histories_put",
    "db_histories_put_many",
    "db_histories_mark_deleted_by_keys",
    "db_histories_remove_by_id",
    "db_histories_remove_all",
    "db_downloads_get_by_id",
    "db_downloads_get_by_key",
    "db_downloads_get_by_keys",
    "db_downloads_get_chapters_json",
    "db_downloads_get_detail_json",
    "db_downloads_get_chapter_payload",
    "db_downloads_get_shelf_by_keys",
    "db_downloads_get_first_by_comic_id",
    "db_downloads_get_all",
    "db_downloads_list_keys_by_source",
    "db_downloads_list_active",
    "db_downloads_count",
    "db_downloads_put",
    "db_downloads_put_many",
    "db_downloads_remove_by_id",
    "db_downloads_remove_all",
    "db_folders_get_by_id",
    "db_folders_get_by_unique_key",
    "db_folders_get_by_sync_id",
    "db_folders_get_all",
    "db_folders_list_by_type",
    "db_folders_list_children",
    "db_folders_list_active_by_type",
    "db_folders_list_active_children",
    "db_folders_list_by_sync_ids",
    "db_folders_count",
    "db_folders_put",
    "db_folders_put_many",
    "db_folders_remove_by_id",
    "db_folders_remove_by_type",
    "db_folders_remove_all",
    "db_links_get_by_id",
    "db_links_get_by_unique_key",
    "db_links_get_all",
    "db_links_list_by_type",
    "db_links_list_by_folder",
    "db_links_list_active_by_type",
    "db_links_list_active_by_folder",
    "db_links_list_shelf_links",
    "db_links_count_active_by_folder",
    "db_links_latest_comic_key_by_folder",
    "db_links_list_active_by_comic",
    "db_links_list_by_comic",
    "db_links_list_by_folder_sync_ids",
    "db_links_count",
    "db_links_put",
    "db_links_put_many",
    "db_links_remove_by_id",
    "db_links_remove_by_type",
    "db_links_remove_all",
    "db_follows_get_by_id",
    "db_follows_get_by_key",
    "db_follows_get_all",
    "db_follows_list_active",
    "db_follows_count",
    "db_follows_put",
    "db_follows_put_many",
    "db_follows_remove_all",
    "db_search_subscriptions_get_by_id",
    "db_search_subscriptions_get_by_key",
    "db_search_subscriptions_get_all",
    "db_search_subscriptions_list_active",
    "db_search_subscriptions_count",
    "db_search_subscriptions_put",
    "db_search_subscriptions_put_many",
    "db_search_subscriptions_remove_all",
    "db_read_preferences_get_by_key",
    "db_read_preferences_get_all",
    "db_read_preferences_list_active",
    "db_read_preferences_count",
    "db_read_preferences_put",
    "db_read_preferences_put_many",
    "db_read_preferences_remove_all",
    "db_read_chapters_get_by_key",
    "db_read_chapters_list_by_comic",
    "db_read_chapters_get_all",
    "db_read_chapters_count",
    "db_read_chapters_put",
    "db_read_chapters_put_many",
    "db_read_chapters_remove_all",
    "db_bookmarks_get_by_id",
    "db_bookmarks_get_by_key",
    "db_bookmarks_get_all",
    "db_bookmarks_count",
    "db_bookmarks_put",
    "db_bookmarks_remove_by_id",
    "db_bookmarks_remove_all",
    "db_download_tasks_get_by_id",
    "db_download_tasks_get_all",
    "db_download_tasks_list_incomplete",
    "db_download_tasks_list_completed",
    "db_download_tasks_list_by_comic_id",
    "db_download_tasks_count",
    "db_download_tasks_count_incomplete",
    "db_download_tasks_put",
    "db_download_tasks_put_many",
    "db_download_tasks_remove_by_id",
    "db_download_tasks_remove_by_ids",
    "db_download_tasks_remove_all",
    "db_download_tasks_save_download_record_with_root_link",
    "db_plugins_list_infos",
    "db_plugins_list_infos_with_scripts",
    "db_plugins_get_info_by_id",
    "db_plugins_get_info_by_uuid",
    "db_plugins_get_info_with_script_by_uuid",
    "db_plugins_get_script_by_uuid",
    "db_plugins_get_script_revision_by_uuid",
    "db_plugins_list_deleted_infos",
    "db_plugins_put_info",
    "db_plugins_put_info_with_script",
    "db_plugins_put_infos",
    "db_plugins_put_infos_with_scripts",
    "db_plugins_put_script",
    "db_plugins_remove_script_by_uuid",
    "db_plugins_remove_info_by_id",
    "db_plugins_remove_infos_by_ids",
    "db_plugins_remove_all_infos",
    "db_plugins_list_configs",
    "db_plugins_get_config_by_id",
    "db_plugins_get_config_by_name",
    "db_plugins_put_config",
    "db_plugins_put_configs",
    "db_plugins_remove_config_by_ids",
    "db_plugins_remove_config_by_name",
    "db_plugins_remove_all_configs",
    "db_user_settings_get",
    "db_user_settings_put",
    "db_user_settings_get_global_data",
    "db_user_settings_put_global_data",
    "db_legacy_list_bika_histories",
    "db_legacy_list_bika_downloads",
    "db_legacy_list_jm_favorites",
    "db_legacy_list_jm_histories",
    "db_legacy_list_jm_downloads",
    "db_legacy_clear_bika_histories",
    "db_legacy_clear_bika_downloads",
    "db_legacy_clear_jm_favorites",
    "db_legacy_clear_jm_histories",
    "db_legacy_clear_jm_downloads",
    "db_legacy_restore_bika_histories",
    "db_legacy_restore_bika_downloads",
    "db_legacy_restore_jm_favorites",
    "db_legacy_restore_jm_histories",
    "db_legacy_restore_jm_downloads",
    "db_replace_synced_comic_data",
    "db_collect_all_data_json",
    "db_restore_backup_data",
];
