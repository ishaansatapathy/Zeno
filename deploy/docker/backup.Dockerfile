# syntax=docker/dockerfile:1.7
#
#   docker build -f deploy/docker/backup.Dockerfile -t zeno/backup .
#
# pg_dump of the same major version as the server, `age` for encryption, and the backup script.
ARG POSTGRES_IMAGE=postgres:16-alpine@sha256:f2f98726820d0342055351c6e9d36e705f5bfffb3dd53ff556325114b08afb6d

FROM ${POSTGRES_IMAGE}
# `upgrade`: the base image is a snapshot, and fixed vulnerabilities in it are already patched upstream. `gosu` is how
# the server image drops root; nothing here starts as root, and it is a Go binary that would need patching for no use.
RUN apk upgrade --no-cache \
 && apk add --no-cache age bash \
 && rm /usr/local/bin/gosu \
 && mkdir /backups && chown postgres:postgres /backups && chmod 700 /backups
COPY --chmod=0755 deploy/backup/backup.sh /usr/local/bin/zeno-backup
COPY --chmod=0755 deploy/backup/restore.sh /usr/local/bin/zeno-restore
USER postgres
ENTRYPOINT ["/usr/local/bin/zeno-backup"]
