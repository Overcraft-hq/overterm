#!/usr/bin/env bash
# The database client's test servers, in Docker: PostgreSQL 16, MySQL 8.4,
# MariaDB 11.4, ClickHouse 24.8, MongoDB 7 (plain and TLS on one port), an S3
# server (RustFS), an SSH bastion, DynamoDB Local, InfluxDB 2.7, 1.11 and 3,
# and Neo4j 5 on ports nothing else uses,
# user `ot`, password `otpass`, database `shop` (where a server has them). Then:
#   OVERTERM_DB_TESTS=1 swift test --filter DatabaseDriverTests
#   (and DynamoDBTests, InfluxDBTests, Neo4jTests)
# `Scripts/database-test-servers.sh stop` removes them.
#
# The search engines are large (~1.3 GB each) and apart:
#   Scripts/database-test-servers.sh search [elasticsearch|opensearch]
# Elasticsearch 8 on :59200 — security on, TLS with its own certificate,
# user `ot` / `otpass` (a superuser made through `elastic`); OpenSearch 2 on
# :59210, its security plugin off (plain http, no user: its admin password
# must pass a policy `otpass` doesn't). Then:
#   OVERTERM_DB_TESTS=1 swift test --filter SearchDriverTests
# `… search stop` removes them; `docker rmi` the images when done.
#
# RabbitMQ is apart too: Scripts/database-test-servers.sh queues — 3.13 with
# its management API on :55672, user `ot` / `otpass`. Then:
#   OVERTERM_DB_TESTS=1 swift test --filter RabbitMQTests
# `… queues stop` removes it.
# Kafka is apart too: Scripts/database-test-servers.sh kafka — Apache Kafka
# 4.1 (KRaft, one node): plaintext on :59092, SASL on :59093 (PLAIN, and
# SCRAM-SHA-256/512 for `ot` / `otpass`), and a topic per codec — ot.codec.gzip,
# .snappy, .lz4, .zstd — written by Kafka's own console producer; beside it
# Confluent's Schema Registry on :58081 (in the broker's network, its own
# container) and two topics its console producers wrote, ot.avro and
# ot.proto. The same SASL listener takes OAUTHBEARER (Kafka's unsecured
# tokens) and GSSAPI (realm OT.TEST, its KDC on :58088 in a container the
# others share, ot@OT.TEST / otpass); :59094 is mTLS. Their CA, certificates
# and krb5.conf are made each run in $TMPDIR/ot-kafka-auth. Then:
# Kafka Connect on :58083 (cp-kafka-connect, its file connectors) and
# ksqlDB on :58089 (ksqldb-server 0.29), in the same network. Then:
#   OVERTERM_DB_TESTS=1 swift test --filter 'KafkaTests|KafkaSchemaTests|KafkaAuthTests|KafkaConnectTests'
# `… kafka stop` removes it.
# Oracle Database is larger still (~2.3 GB), and apart too:
#   Scripts/database-test-servers.sh oracle
# Oracle Database Free (gvenzl/oracle-free:slim) on :51521, service
# FREEPDB1, user `ot` / `otpass` (its app user; SYSTEM's password `otpass`
# too). Then:
#   OVERTERM_DB_TESTS=1 swift test --filter OracleTests
# `… oracle stop` removes it; `docker rmi gvenzl/oracle-free:slim` when done.
set -euo pipefail

if [[ "${1:-}" == "queues" ]]; then
  docker rm -f ot-rabbitmq >/dev/null 2>&1 || true
  if [[ "${2:-}" == "stop" ]]; then
    echo "==> stopped"
    exit 0
  fi
  docker run -d --name ot-rabbitmq -e RABBITMQ_DEFAULT_USER=ot -e RABBITMQ_DEFAULT_PASS=otpass -p 55672:15672 \
    rabbitmq:3-management >/dev/null
  for _ in $(seq 1 90); do
    if curl -sf -u ot:otpass "http://127.0.0.1:55672/api/overview" >/dev/null 2>&1; then break; fi
    sleep 1
  done
  curl -sf -u ot:otpass "http://127.0.0.1:55672/api/overview" >/dev/null || { echo "error: RabbitMQ didn't come up" >&2; exit 1; }
  echo "==> RabbitMQ management :55672 (ot/otpass)"
  exit 0
fi

# Kafka's authentication fixtures: a throwaway CA, the broker's certificate
# for localhost and 127.0.0.1, a client certificate (its key encrypted with
# `otpass`, and as a PKCS#12 bundle with the same passphrase), a Kerberos
# realm's files — made here each run, never committed.
KAFKA_AUTH="${TMPDIR:-/tmp}/ot-kafka-auth"
if [[ "${1:-}" == "kafka" ]]; then
  docker rm -f ot-kafka-connect ot-ksqldb ot-kafka-registry ot-kafka ot-kafka-kdc >/dev/null 2>&1 || true
  rm -rf "$KAFKA_AUTH"
  if [[ "${2:-}" == "stop" ]]; then
    echo "==> stopped"
    exit 0
  fi
  mkdir -p "$KAFKA_AUTH"
  (
    cd "$KAFKA_AUTH"
    openssl req -x509 -newkey rsa:2048 -nodes -days 2 -subj "/CN=ot kafka CA" -keyout ca.key -out ca.pem 2>/dev/null
    openssl req -newkey rsa:2048 -nodes -subj "/CN=localhost" -keyout broker.key -out broker.csr 2>/dev/null
    printf 'subjectAltName=DNS:localhost,IP:127.0.0.1\n' >san.ext
    openssl x509 -req -in broker.csr -CA ca.pem -CAkey ca.key -CAcreateserial -days 2 -extfile san.ext -out broker.crt 2>/dev/null
    # Kafka's PEM keystore: an unencrypted PKCS#8 key, then the chain.
    openssl pkcs8 -topk8 -nocrypt -in broker.key -out broker.p8
    cat broker.p8 broker.crt >broker.pem
    openssl req -newkey rsa:2048 -nodes -subj "/CN=ot-client" -keyout client.plain.key -out client.csr 2>/dev/null
    openssl x509 -req -in client.csr -CA ca.pem -CAkey ca.key -CAcreateserial -days 2 -out client.crt 2>/dev/null
    openssl pkcs8 -topk8 -v2 aes-256-cbc -in client.plain.key -passout pass:otpass -out client.key
    openssl pkcs12 -export -in client.crt -inkey client.plain.key -certfile ca.pem -passout pass:otpass -out client.p12
    rm -f client.plain.key ./*.csr
    # The realm OT.TEST: the KDC on :58088 for this Mac, localhost:88 for
    # the broker, which shares its network.
    printf '[libdefaults]\n default_realm = OT.TEST\n dns_lookup_realm = false\n dns_lookup_kdc = false\n rdns = false\n[realms]\n OT.TEST = {\n  kdc = tcp/127.0.0.1:58088\n }\n[domain_realm]\n localhost = OT.TEST\n' >krb5.conf
    printf '[libdefaults]\n default_realm = OT.TEST\n dns_lookup_realm = false\n dns_lookup_kdc = false\n udp_preference_limit = 1\n[realms]\n OT.TEST = {\n  kdc = localhost:88\n }\n' >krb5-broker.conf
    chmod 644 ./*
  )
  # The KDC holds the network every container here shares — the broker's
  # GSSAPI login needs it up first — so every port is published on it.
  docker run -d --name ot-kafka-kdc -p 59092:9092 -p 59093:9093 -p 59094:9096 -p 58081:8081 -p 58083:8083 -p 58089:8088 -p 58088:88 \
    -v "$KAFKA_AUTH:/auth" alpine:3.22 sh -c '
      apk add --no-cache krb5-server >/dev/null
      printf "[libdefaults]\n default_realm = OT.TEST\n[realms]\n OT.TEST = {\n  kdc = localhost:88\n }\n" >/etc/krb5.conf
      mkdir -p /var/lib/krb5kdc
      printf "[kdcdefaults]\n kdc_ports = 88\n kdc_tcp_ports = 88\n[realms]\n OT.TEST = {\n  database_name = /var/lib/krb5kdc/principal\n  supported_enctypes = aes256-cts-hmac-sha1-96:normal aes128-cts-hmac-sha1-96:normal\n }\n" >/var/lib/krb5kdc/kdc.conf
      kdb5_util create -s -r OT.TEST -P otmaster >/dev/null
      kadmin.local -q "addprinc -pw otpass ot@OT.TEST" >/dev/null
      kadmin.local -q "addprinc -randkey kafka/localhost@OT.TEST" >/dev/null
      kadmin.local -q "ktadd -k /tmp/kafka.keytab kafka/localhost@OT.TEST" >/dev/null
      install -m 644 /tmp/kafka.keytab /auth/kafka.keytab
      exec krb5kdc -n' >/dev/null
  for _ in $(seq 1 120); do
    [[ -s "$KAFKA_AUTH/kafka.keytab" ]] && break
    sleep 1
  done
  [[ -s "$KAFKA_AUTH/kafka.keytab" ]] || { echo "error: the KDC didn't come up" >&2; exit 1; }
  # SASL on :59093 advertises localhost: Kerberos names the broker by host.
  # Each mechanism its own login: OAUTHBEARER takes the unsecured tokens
  # Kafka validates by default (the tests' token endpoint makes them),
  # GSSAPI the realm's keytab. mTLS on :59094 wants a certificate of the CA's.
  docker run -d --name ot-kafka --network container:ot-kafka-kdc -v "$KAFKA_AUTH:/auth:ro" \
    -e KAFKA_NODE_ID=1 -e KAFKA_PROCESS_ROLES=broker,controller \
    -e KAFKA_LISTENERS='PLAINTEXT://:9092,SASL_PLAINTEXT://:9093,CONTROLLER://:9094,INTERNAL://:9095,CLIENTTLS://:9096' \
    -e KAFKA_ADVERTISED_LISTENERS='PLAINTEXT://127.0.0.1:59092,SASL_PLAINTEXT://localhost:59093,INTERNAL://localhost:9095,CLIENTTLS://127.0.0.1:59094' \
    -e KAFKA_LISTENER_SECURITY_PROTOCOL_MAP='CONTROLLER:PLAINTEXT,PLAINTEXT:PLAINTEXT,SASL_PLAINTEXT:SASL_PLAINTEXT,INTERNAL:PLAINTEXT,CLIENTTLS:SSL' \
    -e KAFKA_CONTROLLER_LISTENER_NAMES=CONTROLLER -e KAFKA_CONTROLLER_QUORUM_VOTERS=1@localhost:9094 \
    -e KAFKA_INTER_BROKER_LISTENER_NAME=INTERNAL -e KAFKA_OFFSETS_TOPIC_REPLICATION_FACTOR=1 \
    -e KAFKA_TRANSACTION_STATE_LOG_REPLICATION_FACTOR=1 -e KAFKA_TRANSACTION_STATE_LOG_MIN_ISR=1 -e KAFKA_NUM_PARTITIONS=3 \
    -e KAFKA_SASL_ENABLED_MECHANISMS='PLAIN,SCRAM-SHA-256,SCRAM-SHA-512,OAUTHBEARER,GSSAPI' \
    -e KAFKA_SASL_KERBEROS_SERVICE_NAME=kafka \
    -e KAFKA_LISTENER_NAME_CLIENTTLS_SSL_KEYSTORE_TYPE=PEM -e KAFKA_LISTENER_NAME_CLIENTTLS_SSL_KEYSTORE_LOCATION=/auth/broker.pem \
    -e KAFKA_LISTENER_NAME_CLIENTTLS_SSL_TRUSTSTORE_TYPE=PEM -e KAFKA_LISTENER_NAME_CLIENTTLS_SSL_TRUSTSTORE_LOCATION=/auth/ca.pem \
    -e KAFKA_LISTENER_NAME_CLIENTTLS_SSL_CLIENT_AUTH=required \
    -e KAFKA_OPTS='-Djava.security.krb5.conf=/auth/krb5-broker.conf' \
    -e KAFKA_LISTENER_NAME_SASL__PLAINTEXT_PLAIN_SASL_JAAS_CONFIG='org.apache.kafka.common.security.plain.PlainLoginModule required user_ot="otpass";' \
    -e KAFKA_LISTENER_NAME_SASL__PLAINTEXT_SCRAM___SHA___256_SASL_JAAS_CONFIG='org.apache.kafka.common.security.scram.ScramLoginModule required;' \
    -e KAFKA_LISTENER_NAME_SASL__PLAINTEXT_SCRAM___SHA___512_SASL_JAAS_CONFIG='org.apache.kafka.common.security.scram.ScramLoginModule required;' \
    -e KAFKA_LISTENER_NAME_SASL__PLAINTEXT_OAUTHBEARER_SASL_JAAS_CONFIG='org.apache.kafka.common.security.oauthbearer.OAuthBearerLoginModule required unsecuredLoginStringClaim_sub="broker";' \
    -e KAFKA_LISTENER_NAME_SASL__PLAINTEXT_GSSAPI_SASL_JAAS_CONFIG='com.sun.security.auth.module.Krb5LoginModule required useKeyTab=true storeKey=true keyTab="/auth/kafka.keytab" principal="kafka/localhost@OT.TEST";' \
    apache/kafka:4.1.0 >/dev/null
  bin=/opt/kafka/bin
  for _ in $(seq 1 90); do
    if docker exec ot-kafka "$bin/kafka-broker-api-versions.sh" --bootstrap-server localhost:9095 >/dev/null 2>&1; then break; fi
    sleep 1
  done
  # One credential a request: Kafka refuses two for one user at once.
  for scram in SCRAM-SHA-256 SCRAM-SHA-512; do
    docker exec ot-kafka "$bin/kafka-configs.sh" --bootstrap-server localhost:9095 --alter --entity-type users --entity-name ot \
      --add-config "$scram=[password=otpass]" >/dev/null
  done
  for codec in gzip snappy lz4 zstd; do
    printf 'one\ntwo\nthree\n' | docker exec -i ot-kafka "$bin/kafka-console-producer.sh" --bootstrap-server localhost:9095 \
      --topic "ot.codec.$codec" --compression-codec "$codec" >/dev/null
  done
  docker run -d --name ot-kafka-registry --network container:ot-kafka-kdc \
    -e SCHEMA_REGISTRY_HOST_NAME=localhost -e SCHEMA_REGISTRY_LISTENERS=http://0.0.0.0:8081 \
    -e SCHEMA_REGISTRY_KAFKASTORE_BOOTSTRAP_SERVERS=PLAINTEXT://localhost:9095 \
    confluentinc/cp-schema-registry:8.0.0 >/dev/null
  for _ in $(seq 1 120); do
    if curl -sf "http://127.0.0.1:58081/subjects" >/dev/null 2>&1; then break; fi
    sleep 1
  done
  curl -sf "http://127.0.0.1:58081/subjects" >/dev/null || { echo "error: the Schema Registry didn't come up" >&2; exit 1; }
  # Values as Confluent's own serializers write them: magic 0, the id, the bytes.
  printf '{"id":1,"name":"one"}\n{"id":2,"name":"two"}\n' | docker exec -i ot-kafka-registry kafka-avro-console-producer \
    --bootstrap-server localhost:9095 --topic ot.avro --property schema.registry.url=http://localhost:8081 \
    --property value.schema='{"type":"record","name":"Item","fields":[{"name":"id","type":"int"},{"name":"name","type":"string"}]}' \
    >/dev/null 2>&1
  printf '{"id":1,"name":"one"}\n{"id":2,"name":"two"}\n' | docker exec -i ot-kafka-registry kafka-protobuf-console-producer \
    --bootstrap-server localhost:9095 --topic ot.proto --property schema.registry.url=http://localhost:8081 \
    --property value.schema='syntax = "proto3"; package ot; message Item { int32 id = 1; string name = 2; }' \
    >/dev/null 2>&1
  # Kafka Connect (its file connectors on the plugin path) and ksqlDB, both
  # on the INTERNAL listener, their REST APIs plain and without a user.
  docker run -d --name ot-kafka-connect --network container:ot-kafka-kdc \
    -e CONNECT_BOOTSTRAP_SERVERS=localhost:9095 -e CONNECT_REST_PORT=8083 -e CONNECT_REST_ADVERTISED_HOST_NAME=localhost \
    -e CONNECT_GROUP_ID=ot-connect -e CONNECT_CONFIG_STORAGE_TOPIC=ot-connect-configs \
    -e CONNECT_OFFSET_STORAGE_TOPIC=ot-connect-offsets -e CONNECT_STATUS_STORAGE_TOPIC=ot-connect-status \
    -e CONNECT_CONFIG_STORAGE_REPLICATION_FACTOR=1 -e CONNECT_OFFSET_STORAGE_REPLICATION_FACTOR=1 \
    -e CONNECT_STATUS_STORAGE_REPLICATION_FACTOR=1 \
    -e CONNECT_KEY_CONVERTER=org.apache.kafka.connect.storage.StringConverter \
    -e CONNECT_VALUE_CONVERTER=org.apache.kafka.connect.storage.StringConverter \
    -e CONNECT_PLUGIN_PATH=/usr/share/java,/usr/share/filestream-connectors \
    confluentinc/cp-kafka-connect:8.0.0 >/dev/null
  docker run -d --name ot-ksqldb --network container:ot-kafka-kdc \
    -e KSQL_BOOTSTRAP_SERVERS=localhost:9095 -e KSQL_LISTENERS=http://0.0.0.0:8088 -e KSQL_KSQL_SERVICE_ID=ot_ \
    -e KSQL_KSQL_INTERNAL_TOPIC_REPLICAS=1 -e KSQL_KSQL_STREAMS_REPLICATION_FACTOR=1 -e KSQL_KSQL_SINK_REPLICAS=1 \
    -e KSQL_KSQL_LOGGING_PROCESSING_TOPIC_REPLICATION_FACTOR=1 \
    confluentinc/ksqldb-server:0.29.0 >/dev/null
  for _ in $(seq 1 180); do
    if curl -sf "http://127.0.0.1:58083/" >/dev/null 2>&1 && curl -sf "http://127.0.0.1:58089/info" >/dev/null 2>&1; then break; fi
    sleep 1
  done
  curl -sf "http://127.0.0.1:58083/" >/dev/null || { echo "error: Kafka Connect didn't come up" >&2; exit 1; }
  curl -sf "http://127.0.0.1:58089/info" >/dev/null || { echo "error: ksqlDB didn't come up" >&2; exit 1; }
  echo "==> Kafka :59092 (plaintext), :59093 (SASL, ot/otpass; OAUTHBEARER; GSSAPI ot@OT.TEST/otpass), :59094 (mTLS); Schema Registry :58081; Kafka Connect :58083; ksqlDB :58089; KDC :58088"
  exit 0
fi

if [[ "${1:-}" == "oracle" ]]; then
  docker rm -f ot-oracle >/dev/null 2>&1 || true
  if [[ "${2:-}" == "stop" ]]; then
    echo "==> stopped"
    exit 0
  fi
  docker run -d --name ot-oracle -e ORACLE_PASSWORD=otpass -e APP_USER=ot -e APP_USER_PASSWORD=otpass \
    -p 51521:1521 gvenzl/oracle-free:slim >/dev/null
  # The image's own check: the database open and its PDB too.
  for _ in $(seq 1 300); do
    if docker exec ot-oracle healthcheck.sh >/dev/null 2>&1; then
      echo "==> Oracle Database Free :51521/FREEPDB1 (ot/otpass)"
      exit 0
    fi
    sleep 1
  done
  echo "error: Oracle didn't come up" >&2
  exit 1
fi

if [[ "${1:-}" == "search" ]]; then
  which="${2:-both}"
  if [[ "$which" == "stop" ]]; then
    docker rm -f ot-elasticsearch ot-opensearch >/dev/null 2>&1 || true
    echo "==> stopped"
    exit 0
  fi
  if [[ "$which" == "both" || "$which" == "elasticsearch" ]]; then
    docker rm -f ot-elasticsearch >/dev/null 2>&1 || true
    docker run -d --name ot-elasticsearch -e discovery.type=single-node -e ELASTIC_PASSWORD=otpass \
      -e ES_JAVA_OPTS="-Xms512m -Xmx512m" -e xpack.ml.enabled=false -p 59200:9200 elasticsearch:8.15.3 >/dev/null
    for _ in $(seq 1 120); do
      if curl -sfk -u elastic:otpass "https://127.0.0.1:59200/_cluster/health" >/dev/null 2>&1; then break; fi
      sleep 1
    done
    curl -sfk -u elastic:otpass -X POST "https://127.0.0.1:59200/_security/user/ot" -H 'Content-Type: application/json' \
      -d '{"password": "otpass", "roles": ["superuser"]}' >/dev/null
    echo "==> Elasticsearch :59200 (https, ot/otpass)"
  fi
  if [[ "$which" == "both" || "$which" == "opensearch" ]]; then
    docker rm -f ot-opensearch >/dev/null 2>&1 || true
    docker run -d --name ot-opensearch -e discovery.type=single-node -e DISABLE_SECURITY_PLUGIN=true \
      -e DISABLE_INSTALL_DEMO_CONFIG=true -e OPENSEARCH_JAVA_OPTS="-Xms512m -Xmx512m" -p 59210:9200 \
      opensearchproject/opensearch:2.18.0 >/dev/null
    for _ in $(seq 1 120); do
      if curl -sf "http://127.0.0.1:59210/_cluster/health" >/dev/null 2>&1; then break; fi
      sleep 1
    done
    curl -sf "http://127.0.0.1:59210/_cluster/health" >/dev/null || { echo "error: OpenSearch didn't come up" >&2; exit 1; }
    echo "==> OpenSearch :59210 (http)"
  fi
  exit 0
fi

# MongoDB's TLS: a throwaway CA and a certificate for localhost, made here
# each run (never committed); the tests verify against this CA.
MONGO_TLS="${TMPDIR:-/tmp}/ot-mongodb-tls"

if [[ "${1:-}" == "stop" ]]; then
  docker rm -f ot-pg ot-mysql ot-mariadb ot-ch ot-mongodb ot-minio ot-ssh ot-elasticsearch ot-opensearch ot-oracle ot-rabbitmq ot-dynamodb ot-influxdb ot-influxdb1 ot-influxdb3 ot-neo4j >/dev/null 2>&1 || true
  rm -rf "$MONGO_TLS"
  docker network rm ot-net >/dev/null 2>&1 || true
  echo "==> stopped"
  exit 0
fi

docker rm -f ot-pg ot-mysql ot-mariadb ot-ch ot-mongodb ot-minio ot-ssh ot-dynamodb ot-influxdb ot-influxdb1 ot-influxdb3 ot-neo4j >/dev/null 2>&1 || true
docker network create ot-net >/dev/null 2>&1 || true
# The Server page's sources on: pg_stat_statements preloaded (the tests
# CREATE EXTENSION it), performance_schema on (MariaDB's is off by default).
docker run -d --name ot-pg --network ot-net -e POSTGRES_USER=ot -e POSTGRES_PASSWORD=otpass -e POSTGRES_DB=shop -p 55432:5432 postgres:16 \
  -c shared_preload_libraries=pg_stat_statements >/dev/null
docker run -d --name ot-mysql -e MYSQL_ROOT_PASSWORD=otpass -e MYSQL_DATABASE=shop -e MYSQL_USER=ot -e MYSQL_PASSWORD=otpass \
  -p 53306:3306 mysql:8.4 --performance-schema=ON >/dev/null
docker run -d --name ot-mariadb -e MARIADB_ROOT_PASSWORD=otpass -e MARIADB_DATABASE=shop -e MARIADB_USER=ot -e MARIADB_PASSWORD=otpass \
  -p 53307:3306 mariadb:11.4 --performance-schema=ON >/dev/null
rm -rf "$MONGO_TLS" && mkdir -p "$MONGO_TLS"
(
  cd "$MONGO_TLS"
  openssl req -x509 -newkey rsa:2048 -nodes -days 2 -subj "/CN=ot test CA" -keyout ca.key -out ca.pem 2>/dev/null
  openssl req -newkey rsa:2048 -nodes -subj "/CN=localhost" -keyout server.key -out server.csr 2>/dev/null
  printf 'subjectAltName=DNS:localhost,IP:127.0.0.1\n' >san.ext
  openssl x509 -req -in server.csr -CA ca.pem -CAkey ca.key -CAcreateserial -days 2 -extfile san.ext -out server.crt 2>/dev/null
  cat server.crt server.key >server.pem
  chmod 644 ./*.pem
)
# allowTLS: the same port takes plain and TLS clients.
docker run -d --name ot-mongodb -e MONGO_INITDB_ROOT_USERNAME=ot -e MONGO_INITDB_ROOT_PASSWORD=otpass -p 57017:27017 \
  -v "$MONGO_TLS:/tls:ro" mongo:7 --tlsMode allowTLS --tlsCertificateKeyFile /tls/server.pem --tlsCAFile /tls/ca.pem \
  --tlsAllowConnectionsWithoutCertificates >/dev/null
# ot may manage access: the Users page's tests make SQL users and roles.
docker run -d --name ot-ch -e CLICKHOUSE_USER=ot -e CLICKHOUSE_PASSWORD=otpass -e CLICKHOUSE_DB=shop -e CLICKHOUSE_DEFAULT_ACCESS_MANAGEMENT=1 -p 58123:8123 \
  clickhouse/clickhouse-server:24.8 >/dev/null
# S3, for the storage client: access key `otadmin`, secret `otpass12345`.
# RustFS — MinIO no longer publishes images anyone can pull; this one
# checks signatures as S3 does. Pinned by digest.
docker run -d --name ot-minio -e RUSTFS_ACCESS_KEY=otadmin -e RUSTFS_SECRET_KEY=otpass12345 -p 59000:9000 \
  rustfs/rustfs@sha256:9ca9559533b537d10482fe923288b676ad08f92a7069d9a17327fbae3cab688b >/dev/null
# An SSH bastion for the tunnel (:52222, user `tunnel`, password `tunnelpass`),
# on the same network as PostgreSQL: through it, the database is `ot-pg:5432`.
docker run -d --name ot-ssh --network ot-net -p 52222:22 alpine:3.20 sh -c '
  apk add --no-cache openssh >/dev/null && ssh-keygen -A >/dev/null &&
  adduser -D -s /bin/sh tunnel && echo "tunnel:tunnelpass" | chpasswd &&
  exec /usr/sbin/sshd -D -e -o PasswordAuthentication=yes -o AllowTcpForwarding=yes' >/dev/null

# DynamoDB Local, in memory: any credentials sign.
docker run -d --name ot-dynamodb -p 58800:8000 amazon/dynamodb-local:2.5.4 >/dev/null
# InfluxDB 2: org `ot`, bucket `shop`, token `ot-test-token` (its password
# must be 8 long: `otpass1234`); 1.11 with auth, admin `ot`/`otpass`.
docker run -d --name ot-influxdb -e DOCKER_INFLUXDB_INIT_MODE=setup -e DOCKER_INFLUXDB_INIT_USERNAME=ot \
  -e DOCKER_INFLUXDB_INIT_PASSWORD=otpass1234 -e DOCKER_INFLUXDB_INIT_ORG=ot -e DOCKER_INFLUXDB_INIT_BUCKET=shop \
  -e DOCKER_INFLUXDB_INIT_ADMIN_TOKEN=ot-test-token -p 58086:8086 influxdb:2.7-alpine >/dev/null
docker run -d --name ot-influxdb1 -e INFLUXDB_HTTP_AUTH_ENABLED=true -e INFLUXDB_ADMIN_USER=ot -e INFLUXDB_ADMIN_PASSWORD=otpass \
  -e INFLUXDB_DB=shop -p 58087:8086 influxdb:1.11-alpine >/dev/null
# InfluxDB 3 Core, in memory, without auth (its tokens are made by its own CLI).
docker run -d --name ot-influxdb3 -p 58181:8181 influxdb:3-core influxdb3 serve --node-id ot --object-store memory --without-auth >/dev/null
# Neo4j 5: its user is `neo4j`, a password 8 long (`otpass1234`); HTTP :57474, Bolt :57687.
docker run -d --name ot-neo4j -e NEO4J_AUTH=neo4j/otpass1234 -p 57474:7474 -p 57687:7687 neo4j:5-community >/dev/null

# Ready when each answers.
for _ in $(seq 1 120); do
  if docker exec ot-pg pg_isready -U ot >/dev/null 2>&1 \
    && docker exec ot-mysql mysqladmin ping -uot -potpass --silent >/dev/null 2>&1 \
    && docker exec ot-mariadb mariadb -uot -potpass -e 'SELECT 1' shop >/dev/null 2>&1 \
    && docker exec ot-mongodb mongosh --quiet -u ot -p otpass --eval 'db.runCommand({ ping: 1 }).ok' >/dev/null 2>&1 \
    && curl -sf "http://127.0.0.1:58123/ping" >/dev/null \
    && [[ "$(curl -s -o /dev/null -w '%{http_code}' http://127.0.0.1:59000/)" == "403" ]] \
    && nc -z 127.0.0.1 52222 >/dev/null 2>&1 && docker exec ot-ssh pgrep sshd >/dev/null 2>&1 \
    && [[ "$(curl -s -o /dev/null -w '%{http_code}' http://127.0.0.1:58800/)" == "400" ]] \
    && curl -sf "http://127.0.0.1:58086/ping" >/dev/null && curl -sf "http://127.0.0.1:58087/ping" >/dev/null && curl -sf "http://127.0.0.1:58181/health" >/dev/null \
    && curl -sf "http://127.0.0.1:57474/" >/dev/null; then
    echo "==> PostgreSQL :55432, MySQL :53306, MariaDB :53307, ClickHouse :58123, MongoDB :57017 (CA $MONGO_TLS/ca.pem), S3 (RustFS) :59000, SSH :52222,"
    echo "    DynamoDB Local :58800, InfluxDB 2 :58086, InfluxDB 1.11 :58087, InfluxDB 3 :58181, Neo4j :57474 (Bolt :57687)"
    exit 0
  fi
  sleep 1
done
echo "error: the servers didn't come up" >&2
exit 1
