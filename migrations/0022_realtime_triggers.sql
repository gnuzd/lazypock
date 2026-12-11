-- 0022_realtime_triggers.sql
--
-- The change-event function has existed since 0003, but nothing ever created
-- the trigger on a collection table. The DDL engine now does that for new
-- collections; this installs it on the ones that already exist.

do $mig$
declare
    target_schema text := current_schema();
    table_name text;
begin
    for table_name in
        execute format('select "name" from %I."_collections"', target_schema)
    loop
        execute format(
            'drop trigger if exists lazypock_change_event on %I.%I',
            target_schema,
            table_name
        );
        execute format(
            'create trigger lazypock_change_event after insert or update or delete on %I.%I '
            'for each row execute function lazypock_change_event()',
            target_schema,
            table_name
        );
    end loop;
end
$mig$;
