# syntax=docker/dockerfile:1.7
#
#   docker build -f deploy/docker/backup.Dockerfile -t zeno/backup .
#
# pg_dump of the same major version as the server, `age` for encryption, and the backup script.
ARG POSTGRES_IMAGE=postgres:16-alpine@sha256:f2f98726820d0342055351c6e9d36e705f5bfffb3dd53ff556325114b08afb6d

FROM ${POSTGRES_IMAGE}
RUN apk add --no-cache age bash \
 && mkdir /backups && chown postgres:postgres /backups && chmod 700 /backups
COPY --chmod=0755 deploy/backup/backup.sh /usr/local/bin/zeno-backup
COPY --chmod=0755 deploy/backup/restore.sh /usr/local/bin/zeno-restore
USER postgres
ENTRYPOINT ["/usr/local/bin/zeno-backup"]
