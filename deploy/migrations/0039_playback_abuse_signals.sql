-- A sign-in family is a device approximation. Parallel tabs in one login share it.
alter table playback_sessions add column at_stream_limit boolean;
create index playback_sessions_risk_window on playback_sessions(user_id,started_at desc)
    where at_stream_limit is not null;

-- Optional operator-supplied network ranges. The API makes no external IP lookups.
create table playback_network_metadata (
    prefix cidr primary key,
    asn bigint check (asn between 1 and 4294967295),
    latitude double precision check (latitude between -90 and 90),
    longitude double precision check (longitude between -180 and 180),
    accuracy_km integer check (accuracy_km between 1 and 2000),
    is_proxy boolean not null default false,
    check (num_nonnulls(latitude,longitude,accuracy_km) in (0,3))
);
create index playback_network_metadata_contains on playback_network_metadata using gist (prefix inet_ops);

create function account_playback_risk(p_viewer uuid,p_course uuid)
returns integer language sql stable as $$
    with recent as (
        select s.started_at,(s.started_at at time zone 'Asia/Kolkata')::date as day,
               case when family(s.ip)=6 then network(set_masklen(s.ip,64)) else s.ip::cidr end as address_group,
               s.viewer_family_id,s.at_stream_limit,m.asn,
               case when not m.is_proxy then m.latitude end as lat,
               case when not m.is_proxy then m.longitude end as lon,
               case when not m.is_proxy then m.accuracy_km end as accuracy
        from playback_sessions s
        left join lateral (
            select asn,latitude,longitude,accuracy_km,is_proxy
            from playback_network_metadata
            where s.ip <<= prefix
            order by masklen(prefix) desc limit 1
        ) m on s.ip is not null
        where s.user_id=p_viewer and s.at_stream_limit is not null
          and s.started_at>=(((now() at time zone 'Asia/Kolkata')::date-1)::timestamp at time zone 'Asia/Kolkata')
          and (p_course is null or exists (
              select 1 from lessons l where l.id=s.lesson_id and l.course_id=p_course
          ))
    ), observed as (
        select *,
               lag(started_at) over history as preceding,
               lag(lat) over history as prior_lat,
               lag(lon) over history as prior_lon,
               lag(accuracy) over history as prior_accuracy
        from recent
        window history as (order by started_at,address_group,viewer_family_id)
    ), days as (
        select day,count(distinct address_group) as networks,count(distinct viewer_family_id) as devices,
               count(distinct asn) as asns,count(*) filter (where at_stream_limit) as near_cap,
               bool_or(case when lat is not null and prior_lat is not null
                                 and started_at>preceding and started_at-preceding<=interval '4 hours' then
                   12742*asin(sqrt(least(1::double precision,
                        sin(radians(lat-prior_lat)/2)^2
                        +cos(radians(lat))*cos(radians(prior_lat))*sin(radians(lon-prior_lon)/2)^2)))
                       -accuracy-prior_accuracy
                       > greatest(500,1100*extract(epoch from started_at-preceding)/3600)
                   else false end) as travel
        from observed
        group by day
    )
    select coalesce(max(least(100,
           case when networks>=5 and devices>=4 then 30 when networks>=5 then 10 else 0 end
         + case when devices>=4 then 25 else 0 end
         + case when near_cap>=3 and devices>=2 then 25 else 0 end
         + case when asns>=4 and devices>=2 then 10 else 0 end
         + case when travel then 20 else 0 end)),0)
    from days
$$;
