-- Collections declared by a plugin record their owner so uninstalling can leave
-- data in place and a reinstall can adopt it. Deliberately no foreign key to
-- _plugins: removing the plugin row must not drop the collection.
alter table _collections add column if not exists plugin_id text;

create index if not exists _collections_plugin_id_idx
    on _collections (plugin_id)
    where plugin_id is not null;
