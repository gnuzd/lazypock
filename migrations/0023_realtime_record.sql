-- 0023_realtime_record.sql
--
-- Include the affected row in the notification so an SSE client does not need a
-- second request. `pg_notify` payloads are capped at 8 kB, so a large row is
-- omitted instead of making the write itself fail; clients then fall back to the
-- record id.
do $mig$
declare
    target_schema text := current_schema();
begin
    execute format($q$
        create or replace function lazypock_change_event() returns trigger
            language plpgsql
            security definer
            set search_path = pg_catalog, pg_temp
            as $body$
        declare
            change_id bigint;
            operation text;
            target_id  text;
            row_data   jsonb;
            payload    jsonb;
        begin
            operation := case tg_op
                when 'INSERT' then 'create'
                when 'UPDATE' then 'update'
                else 'delete'
            end;

            target_id := case when tg_op = 'DELETE' then old.id::text else new.id::text end;
            row_data := case when tg_op = 'DELETE' then to_jsonb(old) else to_jsonb(new) end;

            insert into %I._rt_log (collection, op, record_id, origin)
            values (
                tg_table_name,
                operation,
                target_id,
                nullif(current_setting('request.connection_id', true), '')
            )
            returning id into change_id;

            payload := jsonb_build_object(
                'i', change_id,
                'c', tg_table_name,
                'op', operation,
                'id', target_id,
                'o', nullif(current_setting('request.connection_id', true), '')
            );
            if octet_length(row_data::text) <= 6500 then
                payload := payload || jsonb_build_object('r', row_data);
            end if;

            perform pg_notify('lazypock_rt', payload::text);

            return null;
        end
        $body$;
    $q$, target_schema);
end
$mig$;
